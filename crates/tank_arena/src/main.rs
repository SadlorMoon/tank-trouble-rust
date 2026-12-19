//! Pure 4399 v4.0 headless Bot SDK Arena CLI (`tank_arena`).
#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process;

use tank_arena::{
    parse_equipment, parse_weapon, run_arena, run_connect, ArenaConfig, BotSpec, ConnectConfig,
    ThinkingBudget, DEFAULT_BOT_TIMEOUT_MS, SDK_PROTOCOL_VERSION,
};
use tank_arena::ledger::{now_ms, span_text, GameEnd, GameStart, Ledger, SeatEnd, Tier};
use tank_arena::overview;
use tank_core::{EquipmentKind, MazeOptions, WeaponKind};

fn print_help() {
    println!(
        "tank_arena — Pure 4399 v4.0 Headless Bot SDK Arena (Protocol v{SDK_PROTOCOL_VERSION})

USAGE:
  tank_arena [OPTIONS]
  tank_arena rules [--json]
  tank_arena replay <FILE.ttrep> [--seat S] [--from N] [--to N] [--before-death N]
  tank_arena connect --server <ADDR> --room <ROOM> --bot <SPEC> [CONNECT_OPTIONS]
  tank_arena progress [<0-100> <NOTE>]
  tank_arena budget [--json]

SUBCOMMANDS:
  rules [--json]              Print authoritative machine-readable 4399 physics & weapon rules JSON
  replay <FILE.ttrep>         Print the replay one frame per JSON line: keys per seat (f b l r s, . = up),
                              tanks, team says, thoughts and kills; --seat S adds the exact observation
                              that seat was sent; --before-death N keeps only N frames before each death
  connect [CONNECT_OPTIONS]   Connect an SDK Bot to a live online tank_server room (SeatRole::BotBridge)
  progress <0-100> <NOTE>     Training package only: report your own progress estimate and one short
                              line; the person watching sees it with the games and time the arena
                              recorded, and it goes into 进度记录.md. Without arguments prints the budget
  budget [--json]             Training package only: tier, time used and left, games recorded

TRAINING PACKAGE (budget.json beside bin/):
  Every game any command starts is written to ledger/games.jsonl before it starts.
  The clock starts at the first game, progress report or budget query in this package.
  Saver tier: no new game once max_minutes have passed (a game already running plays to
  its end); up to max_parallel games in parallel (extra ones wait). Free tier: no limits, still recorded.

ARENA OPTIONS:
  --bot <SPEC>                Repeatable (2..=8): `laika` | `cmd:<COMMAND>`
  --bot-dir SLOT:PATH         Explicit working directory for that command Bot
  --no-team-chat              Drop say (including delivery and replay)
  --name <NAME>               Repeatable display name per slot (defaults to Laika1/Bot1/etc.)
  --seed <u64>                Initial RNG seed (default: 4399; round r uses seed + r)
  --rounds <usize>            Number of rounds to run (default: 1)
  --max-ticks <u64>           Max ticks per round at 25 Hz (default: 1500 for <=4p, 2250 for 5-6p, 3000 for 7-8p)
  --maze <W>x<H>              Fixed maze grid dimensions, e.g. 5x5, 7x5
  --open-dead-ends            Open dead ends when using --maze
  --crate-max <usize>         Max simultaneous crates, 0..=10 (default: 3)
  --crate-interval <f64>      Crate spawn interval multiplier, 0.05..=2.0 (default: 1.0)
  --mode classic|brawl|item   Classic (default), fixed 75+50n drops or opening items only
  --item-mode same|different  Item variant (default: same); nine-item independent rotation
  --item-pool shield,laser    Targeted drill, unique items only; default full nine
  --item-seed N --item-index N  Training deck and zero-based draw offset (item only)
  --brawl-crates              Legacy extra spawns after classic first wave; not --mode brawl
  --timeout-ms <u64>          Per-tick bot reply budget in ms; timeout keeps previous keys (default: {DEFAULT_BOT_TIMEOUT_MS})
  --start-weapon <SLOT>:<W>   Repeatable: bullet|laser|frag|gatling|homing|remote|rc_missile|death_ray|mine
  --start-equip <SLOT>:<E>    Repeatable: shield|el_toro|none
  --spread-spawns             Spread initial tank spawns maximally across maze cells
  --teams <T0,T1,...>         Custom team IDs per slot (e.g. 0,0,1,1 for 2v2; 0,1,1 for 1v2; 0,0,1,1,2,2 for 2v2v2)
  --spawn-crate-at-start      Attempt to spawn one crate at tick 0 of each round
  --replay <PATH>             Save .ttrep v2 replay (round 1 if --rounds 1, else most action-packed round)
  --telemetry <PATH>          Write full JSON TelemetryReport to file
  --bot-stderr <DIR>          Keep each command bot's stderr as DIR/seat<N>_stderr.txt
                              (up to 1 MiB each). In a training package this defaults
                              to ledger/bot_stderr/<game id>/; empty files are removed.
  --json                      Print concise JSON telemetry summary to stdout
  -h, --help                  Show this help message

CONNECT OPTIONS:
  --server <ADDR>             WebSocket server address (e.g. ws://127.0.0.1:18080 or 127.0.0.1:18080)
  --room <ROOM>               Target online room ID
  --bot <SPEC>                Bot specification (`laika` | `cmd:<COMMAND>`)
  --name <NAME>               Optional player display name in room lobby
  --timeout-ms <u64>          Per-tick bot reply budget in ms before reusing previous keys (default: {DEFAULT_BOT_TIMEOUT_MS})
  --rounds <usize>            Disconnect cleanly after completing N rounds (default: unlimited)
  --portrait <FILE>           Picture for this bot's seat card: JPEG, PNG or WebP of at most 32 KiB,
                              or an animated TTAP file of at most 60 KiB; the picture at most 4096 px
                              a side and 2048x2048 px in all (see docs/BOT_SDK_4399.md)
  --no-ready                  Do not automatically send SetReady(true) upon joining lobby
  --json                      Print ConnectReport JSON to stdout on completion"
    );
}

fn parse_maze_dims(raw: &str) -> Result<(u32, u32), String> {
    let lower = raw.trim().to_ascii_lowercase();
    let Some((w, h)) = lower.split_once('x') else {
        return Err(format!("invalid --maze `{raw}` (expected <W>x<H>, e.g. 7x5)"));
    };
    let width: u32 = w
        .parse()
        .map_err(|_| format!("invalid maze width in `{raw}`"))?;
    let height: u32 = h
        .parse()
        .map_err(|_| format!("invalid maze height in `{raw}`"))?;
    if !MazeOptions::supported_size(width,height) {
        return Err(format!("maze dimensions must be 1..=256 per axis and at most 4096 cells, got `{raw}`"));
    }
    Ok((width, height))
}

fn parse_slot_weapon(raw: &str) -> Result<(usize, WeaponKind), String> {
    let Some((slot_str, w_str)) = raw.split_once(':') else {
        return Err(format!(
            "invalid --start-weapon `{raw}` (expected <SLOT>:<WEAPON>)"
        ));
    };
    let slot: usize = slot_str
        .trim()
        .parse()
        .map_err(|_| format!("invalid slot in --start-weapon `{raw}`"))?;
    let weapon = parse_weapon(w_str)
        .ok_or_else(|| format!("unknown weapon `{w_str}` in --start-weapon `{raw}`"))?;
    Ok((slot, weapon))
}

fn parse_slot_equip(raw: &str) -> Result<(usize, Option<EquipmentKind>), String> {
    let Some((slot_str, e_str)) = raw.split_once(':') else {
        return Err(format!(
            "invalid --start-equip `{raw}` (expected <SLOT>:<EQUIP>)"
        ));
    };
    let slot: usize = slot_str
        .trim()
        .parse()
        .map_err(|_| format!("invalid slot in --start-equip `{raw}`"))?;
    let equip = parse_equipment(e_str)
        .ok_or_else(|| format!("unknown equipment `{e_str}` in --start-equip `{raw}`"))?;
    Ok((slot, equip))
}

enum CliCommand {
    Help,
    Rules { json_stdout: bool },
    Replay {
        path: PathBuf,
        options: tank_arena::replay_dump::DumpOptions,
    },
    Connect {
        config: ConnectConfig,
        json_stdout: bool,
    },
    Arena {
        config: Box<ArenaConfig>,
        json_stdout: bool,
    },
    Progress {
        report: Option<(u8, String)>,
    },
    Budget {
        json_stdout: bool,
    },
    /// For the person watching; deliberately left out of `--help` (see `overview.rs`).
    Overview {
        roots: Vec<PathBuf>,
        out: Option<PathBuf>,
        all: bool,
        watch: bool,
        open: bool,
    },
}

fn parse_connect_args<I: IntoIterator<Item = String>>(raw_args: I) -> Result<CliCommand, String> {
    let mut args = raw_args.into_iter();
    let mut server: Option<String> = None;
    let mut room: Option<String> = None;
    let mut bot: Option<BotSpec> = None;
    let mut name: Option<String> = None;
    let mut timeout_ms = DEFAULT_BOT_TIMEOUT_MS;
    let mut auto_ready = true;
    let mut max_rounds: Option<usize> = None;
    let mut json_stdout = false;
    let mut portrait: Option<Vec<u8>> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--portrait" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--portrait requires a file path".to_string())?;
                portrait = Some(tank_arena::read_portrait_file(std::path::Path::new(&val))?);
            }
            "--server" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--server requires an address value".to_string())?;
                server = Some(val);
            }
            "--room" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--room requires a room ID value".to_string())?;
                room = Some(val);
            }
            "--bot" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--bot requires a bot specification".to_string())?;
                bot = Some(BotSpec::parse(&val)?);
            }
            "--name" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--name requires a value".to_string())?;
                name = Some(val);
            }
            "--timeout-ms" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--timeout-ms requires a u64 value".to_string())?;
                timeout_ms = val
                    .parse()
                    .map_err(|_| format!("invalid --timeout-ms `{val}`"))?;
            }
            "--rounds" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--rounds requires a usize value".to_string())?;
                let parsed: usize = val
                    .parse()
                    .map_err(|_| format!("invalid --rounds `{val}`"))?;
                if parsed == 0 {
                    return Err("--rounds must be at least 1".to_string());
                }
                max_rounds = Some(parsed);
            }
            "--no-ready" => {
                auto_ready = false;
            }
            "--auto-ready" => {
                auto_ready = true;
            }
            "--json" => {
                json_stdout = true;
            }
            other => {
                return Err(format!(
                    "unknown argument `{other}` for `connect` (use --help for usage)"
                ));
            }
        }
    }

    let server = server.ok_or_else(|| "`connect` requires --server <ADDR>".to_string())?;
    let room = room.ok_or_else(|| "`connect` requires --room <ROOM>".to_string())?;
    let bot = bot.ok_or_else(|| "`connect` requires --bot <SPEC>".to_string())?;

    Ok(CliCommand::Connect {
        config: ConnectConfig {
            server,
            room,
            bot,
            name,
            timeout_ms,
            auto_ready,
            max_rounds,
            portrait,
        },
        json_stdout,
    })
}

fn parse_replay_args<I: IntoIterator<Item = String>>(raw_args: I) -> Result<CliCommand, String> {
    let mut args = raw_args.into_iter();
    let mut path: Option<PathBuf> = None;
    let mut options = tank_arena::replay_dump::DumpOptions::default();
    let num = |flag: &str, v: Option<String>| -> Result<u32, String> {
        let v = v.ok_or_else(|| format!("{flag} requires a number"))?;
        v.parse().map_err(|_| format!("invalid {flag} `{v}`"))
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--seat" => options.seat = Some(num("--seat", args.next())? as usize),
            "--from" => options.from = Some(num("--from", args.next())?),
            "--to" => options.to = Some(num("--to", args.next())?),
            "--before-death" => options.before_death = Some(num("--before-death", args.next())?),
            other if other.starts_with("--") => {
                return Err(format!("unknown argument `{other}` for `replay`"));
            }
            other => {
                if path.replace(PathBuf::from(other)).is_some() {
                    return Err("`replay` takes one .ttrep file".to_string());
                }
            }
        }
    }
    let path = path.ok_or_else(|| "`replay` requires a .ttrep file".to_string())?;
    Ok(CliCommand::Replay { path, options })
}

fn parse_args_from(raw_args: Vec<String>) -> Result<CliCommand, String> {
    if raw_args.first().map(String::as_str) == Some("rules") {
        let mut json_stdout = false;
        for arg in raw_args.iter().skip(1) {
            match arg.as_str() {
                "--json" => json_stdout = true,
                "-h" | "--help" => return Ok(CliCommand::Help),
                other => {
                    return Err(format!(
                        "unknown argument `{other}` for `rules` (expected optional `--json`)"
                    ));
                }
            }
        }
        return Ok(CliCommand::Rules { json_stdout });
    }

    if raw_args.first().map(String::as_str) == Some("replay") {
        return parse_replay_args(raw_args.into_iter().skip(1));
    }

    if raw_args.first().map(String::as_str) == Some("connect") {
        return parse_connect_args(raw_args.into_iter().skip(1));
    }

    if raw_args.first().map(String::as_str) == Some("progress") {
        let rest: Vec<String> = raw_args.into_iter().skip(1).collect();
        if rest.iter().any(|a| a == "-h" || a == "--help") {
            return Ok(CliCommand::Help);
        }
        if rest.is_empty() {
            return Ok(CliCommand::Progress { report: None });
        }
        let percent: u8 = rest[0]
            .trim_end_matches('%')
            .parse()
            .ok()
            .filter(|p| *p <= 100)
            .ok_or_else(|| format!("progress needs a whole number 0..=100 first, got `{}`", rest[0]))?;
        let note = rest[1..].join(" ");
        if note.trim().is_empty() {
            return Err("progress needs one short line after the number, e.g. progress 40 \"在调乱斗躲子弹\"".into());
        }
        return Ok(CliCommand::Progress { report: Some((percent, note)) });
    }

    if raw_args.first().map(String::as_str) == Some("budget") {
        let mut json_stdout = false;
        for arg in raw_args.iter().skip(1) {
            match arg.as_str() {
                "--json" => json_stdout = true,
                "-h" | "--help" => return Ok(CliCommand::Help),
                other => return Err(format!("unknown argument `{other}` for `budget` (expected optional `--json`)")),
            }
        }
        return Ok(CliCommand::Budget { json_stdout });
    }

    if raw_args.first().map(String::as_str) == Some("overview") {
        let (mut roots, mut out, mut all, mut watch, mut open) = (Vec::new(), None, false, false, false);
        let mut args = raw_args.into_iter().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--root" => roots.push(PathBuf::from(args.next().ok_or("--root needs a folder")?)),
                "--out" => out = Some(PathBuf::from(args.next().ok_or("--out needs a file")?)),
                "--all" => all = true,
                "--watch" => watch = true,
                "--open" => open = true,
                other => {
                    return Err(format!(
                        "unknown argument `{other}` for `overview` (expected --root DIR, --out FILE, --all, --watch, --open)"
                    ))
                }
            }
        }
        return Ok(CliCommand::Overview { roots, out, all, watch, open });
    }

    let mut args = raw_args.into_iter();
    let mut config = ArenaConfig {
        bots: Vec::new(),
        ..ArenaConfig::default()
    };
    let mut requested_mode=None;
    let mut item_mode=None;
    let mut crate_flags=false;
    let mut item_index_given=false;
    let mut maze_dims: Option<(u32, u32)> = None;
    let mut open_dead_ends = false;
    let mut json_stdout = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--bot" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--bot requires a value".to_string())?;
                config.bots.push(BotSpec::parse(&val)?);
            }
            "--name" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--name requires a value".to_string())?;
                config.names.push(val);
            }
            "--seed" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--seed requires a u64 value".to_string())?;
                config.seed = val
                    .parse()
                    .map_err(|_| format!("invalid --seed `{val}`"))?;
            }
            "--rounds" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--rounds requires a usize value".to_string())?;
                config.rounds = val
                    .parse()
                    .map_err(|_| format!("invalid --rounds `{val}`"))?;
            }
            "--max-ticks" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--max-ticks requires a u64 value".to_string())?;
                config.max_ticks = val
                    .parse()
                    .map_err(|_| format!("invalid --max-ticks `{val}`"))?;
                config.max_ticks_explicit = true;
            }
            "--maze" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--maze requires <W>x<H>".to_string())?;
                maze_dims = Some(parse_maze_dims(&val)?);
            }
            "--open-dead-ends" => {
                open_dead_ends = true;
            }
            "--no-team-chat"=>config.team_chat=false,
            "--bot-dir"=>{
                let raw=args.next().ok_or("missing --bot-dir SLOT:PATH")?;
                let (id,dir)=raw.split_once(':').ok_or("expected --bot-dir SLOT:PATH")?;
                let slot=id.parse().map_err(|_|"invalid --bot-dir slot")?;
                if dir.is_empty() || config.bot_dirs.insert(slot,PathBuf::from(dir)).is_some(){return Err("missing or duplicate --bot-dir".into());}
            }
            "--mode" => {
                let value=args.next().ok_or("--mode requires classic|brawl|item")?;
                if requested_mode.replace(value).is_some(){return Err("duplicate --mode".into());}
            }
            "--item-mode" => {
                let value=args.next().ok_or("--item-mode requires same|different")?;
                if item_mode.replace(value).is_some(){return Err("duplicate --item-mode".into());}
            }
            "--item-pool" => {
                let raw=args.next().ok_or("missing --item-pool")?;
                config.item_pool=raw.split(',').map(|s|tank_core::ITEMS.into_iter().find(|item|item.sdk_name()==s.trim()).ok_or_else(||format!("unknown special item: {s}"))).collect::<Result<_,_>>()?;
                item_index_given=true;
            }
            "--item-seed" => {
                config.item_seed=Some(args.next().ok_or("missing --item-seed")?.parse().map_err(|_|"invalid --item-seed")?);
            }
            "--item-index" => {
                config.item_index=args.next().ok_or("missing --item-index")?.parse().map_err(|_|"invalid --item-index")?;
                item_index_given=true;
            }
            "--crate-max" => {
                crate_flags=true;
                let val = args
                    .next()
                    .ok_or_else(|| "--crate-max requires a usize value".to_string())?;
                config.crate_max = val
                    .parse()
                    .map_err(|_| format!("invalid --crate-max `{val}`"))?;
            }
            "--crate-interval" => {
                crate_flags=true;
                let val = args
                    .next()
                    .ok_or_else(|| "--crate-interval requires an f64 value".to_string())?;
                config.crate_interval_mult = val
                    .parse()
                    .map_err(|_| format!("invalid --crate-interval `{val}`"))?;
            }
            "--timeout-ms" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--timeout-ms requires a u64 value".to_string())?;
                config.timeout_ms = val
                    .parse()
                    .map_err(|_| format!("invalid --timeout-ms `{val}`"))?;
            }
            "--start-weapon" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--start-weapon requires <SLOT>:<WEAPON>".to_string())?;
                config.start_weapons.push(parse_slot_weapon(&val)?);
            }
            "--start-equip" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--start-equip requires <SLOT>:<EQUIP>".to_string())?;
                config.start_equips.push(parse_slot_equip(&val)?);
            }
            "--brawl-crates" => {
                config.brawl_crates = true;
            }
            "--brawl-shield" => {
                // Deprecated alias kept silent for backward compatibility with older scripts.
                config.brawl_shield = true;
            }
            "--spread-spawns" => {
                config.spread_spawns = true;
            }
            "--team-2v2" => {
                // Hidden backward-compatible alias for `--teams 0,0,1,1`.
                config.teams = Some(vec![0, 0, 1, 1]);
            }
            "--teams" => {
                let val = args.next().ok_or_else(|| {
                    "--teams requires comma-separated team IDs, e.g. 0,1,1".to_string()
                })?;
                let parsed: Result<Vec<u8>, String> = val
                    .split(',')
                    .map(|s| {
                        s.trim()
                            .parse::<u8>()
                            .map_err(|_| format!("invalid team id `{s}` in --teams `{val}`"))
                    })
                    .collect();
                config.teams = Some(parsed?);
            }
            "--spawn-crate-at-start" => {
                config.spawn_crate_at_start = true;
            }
            "--replay" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--replay requires a path".to_string())?;
                config.replay_path = Some(PathBuf::from(val));
            }
            "--telemetry" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--telemetry requires a path".to_string())?;
                config.telemetry_path = Some(PathBuf::from(val));
            }
            "--bot-stderr" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--bot-stderr requires a folder".to_string())?;
                config.bot_stderr_dir = Some(PathBuf::from(val));
            }
            "--json" => {
                json_stdout = true;
            }
            other => {
                return Err(format!("unknown argument `{other}` (use --help for usage)"));
            }
        }
    }

    use tank_core::MatchMode;
    if requested_mode.is_some() && (config.brawl_crates || config.brawl_shield){
        return Err("legacy --brawl-crates/--brawl-shield conflicts with --mode".into());
    }
    config.mode=match requested_mode.as_deref().unwrap_or("classic") {
        "classic"=>MatchMode::Classic, "brawl"=>MatchMode::Brawl,
        "item"=>match item_mode.as_deref().unwrap_or("same") {
            "same"=>MatchMode::ItemSame,"different"=>MatchMode::ItemDifferent,
            _=>return Err("--item-mode requires same|different".into())
        }, _=>return Err("--mode requires classic|brawl|item".into())
    };
    if config.mode.item_mode().is_none() && (item_mode.is_some() || config.item_seed.is_some() || item_index_given){
        return Err("--item-* requires --mode item".into());
    }
    if config.mode!=MatchMode::Classic && (crate_flags || config.spawn_crate_at_start){
        return Err("fixed mode conflicts with --crate-max/--crate-interval/--spawn-crate-at-start".into());
    }
    if config.mode!=MatchMode::Classic && (!config.start_equips.is_empty() || !config.start_weapons.is_empty()){
        return Err("fixed mode conflicts with --start-weapon/--start-equip; use --mode item --item-pool for drills".into());
    }
    if config.brawl_crates {
        eprintln!("legacy --brawl-crates: classic timer plus extra attempts; use --mode brawl for 75 + 50n");
    }
    if config.bots.is_empty() {
        config.bots = vec![BotSpec::Laika, BotSpec::Laika];
    }

    if let Some((width, height)) = maze_dims {
        config.fixed_maze = Some(MazeOptions {
            width,
            height,
            open_dead_ends,
        });
    } else if open_dead_ends {
        config.fixed_maze = Some(MazeOptions {
            open_dead_ends: true,
            ..MazeOptions::default()
        });
    }

    Ok(CliCommand::Arena {
        config: Box::new(config),
        json_stdout,
    })
}

/// Drop the seats' empty stderr files, and the folder too if the ledger made it and
/// nothing is left; name the files that hold something.
fn report_bot_stderr(dir: &std::path::Path, seats: usize, own_folder: bool) {
    let mut kept = Vec::new();
    for seat in 0..seats {
        let path = dir.join(format!("seat{seat}_stderr.txt"));
        match std::fs::metadata(&path) {
            Ok(m) if m.len() == 0 => {
                let _ = std::fs::remove_file(&path);
            }
            Ok(_) => kept.push(path),
            Err(_) => {}
        }
    }
    if kept.is_empty() && own_folder {
        let _ = std::fs::remove_dir(dir);
    }
    for path in kept {
        eprintln!("bot stderr: {}", path.display());
    }
}

fn training_ledger() -> Ledger {
    match Ledger::find() {
        Ok(Some(l)) => l,
        Ok(None) => {
            eprintln!(
                "error: no budget.json beside this arena's bin/ folder: not a training package, nothing is recorded"
            );
            process::exit(2);
        }
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    }
}

fn print_status(ledger: &Ledger) {
    let s = ledger.status();
    let label = s.tier.label();
    match (s.max_minutes, s.remaining_ms) {
        (Some(max), Some(0)) => println!(
            "{label}: the {max}-minute limit is up ({} since the first use of the arena); no new games",
            span_text(s.used_ms)
        ),
        (Some(max), Some(left)) => println!(
            "{label}: {} used of {max} minutes, {} left (from the first use of the arena)",
            span_text(s.used_ms),
            span_text(left)
        ),
        _ => println!("{label}: {} since the first use of the arena, no time limit", span_text(s.used_ms)),
    }
    match (s.max_games, s.remaining_games) {
        (Some(max), Some(left)) => println!("games: {} / {max} used, {left} left", s.used_games),
        _ => println!("games: {} recorded", s.used_games),
    }
    if s.tier == Tier::Saver {
        let slots = s.max_parallel.unwrap_or(1);
        if slots <= 1 {
            println!("one game at a time: a second arena waits for the running game");
        } else {
            println!("up to {slots} games in parallel: extra arenas wait for a free slot");
        }
        if s.submission_wait_ms > 0 {
            println!(
                "省钱档满 28 分钟才能交卷，还需 {} 秒。请继续复盘、改进和实测，不得空等。",
                s.submission_wait_ms.div_ceil(1000)
            );
        } else if s.max_minutes == Some(30) {
            println!("已满 28 分钟，可以封版交卷。");
        }
    }
    println!("diary: {}", ledger.diary_path().display());
}

/// Opens the page in the default browser; the page reloads itself from then on.
fn open_in_browser(path: &std::path::Path) {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    // explorer exits with 1 even when it opened the file, so only a failure to start counts.
    if let Err(err) = process::Command::new(opener).arg(path).status() {
        eprintln!("没能打开浏览器（{err}），请自己双击 {}", path.display());
    }
}

fn run_overview(roots: Vec<PathBuf>, out: Option<PathBuf>, all: bool, watch: bool, mut open: bool) {
    let roots = if roots.is_empty() { overview::default_roots() } else { roots };
    let out = match out {
        Some(out) => out,
        None => env::current_dir().unwrap_or_default().join(overview::OVERVIEW_FILE),
    };
    let places: Vec<String> = roots.iter().map(|r| r.display().to_string()).collect();
    println!("在这些文件夹下面找训练目录（最多往下三层）：{}", places.join("；"));
    if watch {
        println!("每 {} 秒更新一次；关掉这个窗口就停。", overview::REFRESH_SECS);
    }
    let mut shown = None;
    loop {
        match overview::write_overview(&roots, &out, all, now_ms()) {
            Ok(n) if shown != Some(n) => {
                println!("进度总览：{}（{n} 个训练）", out.display());
                shown = Some(n);
            }
            Ok(_) => {}
            Err(err) => {
                eprintln!("error: {err}");
                if !watch {
                    process::exit(1);
                }
            }
        }
        if open {
            open_in_browser(&out);
            open = false;
        }
        if !watch {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(overview::REFRESH_SECS));
    }
}

fn game_start(config: &ArenaConfig) -> GameStart {
    GameStart {
        rounds: config.rounds as u64,
        seed: config.seed,
        mode: match config.mode {
            tank_core::MatchMode::Classic => "classic",
            tank_core::MatchMode::Brawl => "brawl",
            tank_core::MatchMode::ItemSame => "item_same",
            tank_core::MatchMode::ItemDifferent => "item_different",
        }
        .to_string(),
        bots: config
            .bots
            .iter()
            .map(|b| match b {
                BotSpec::Command(c) => format!("cmd:{c}"),
                other => other.kind_label(),
            })
            .collect(),
        teams: config.teams.clone(),
        team_chat: config.team_chat,
        timeout_ms: config.timeout_ms,
    }
}

fn game_end(outcome: &Result<tank_arena::ArenaResult, String>) -> GameEnd {
    match outcome {
        Err(err) => GameEnd { ok: false, error: Some(err.clone()), ..Default::default() },
        Ok(r) => {
            let t = &r.telemetry;
            GameEnd {
                ok: true,
                error: None,
                rounds_played: t.rounds as u64,
                scores: t.scores.clone(),
                ticks: t.total_ticks,
                seats: t
                    .per_slot
                    .iter()
                    .map(|s| SeatEnd {
                        name: s.name.clone(),
                        timeouts: s.timeouts,
                        invalid_replies: s.invalid_replies,
                        crashed: s.crashed_at.is_some(),
                        max_latency_ms: s.max_latency_ms,
                        max_processed_latency_ms: s.max_processed_latency_ms,
                    })
                    .collect(),
            }
        }
    }
}

fn main() {
    let cmd = match parse_args_from(env::args().skip(1).collect()) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    };

    match cmd {
        CliCommand::Help => {
            print_help();
        }
        CliCommand::Rules { json_stdout } => {
            let compact = tank_core::rules::rules_json();
            if json_stdout {
                println!("{compact}");
            } else if let Ok(val) = serde_json::from_str::<serde_json::Value>(&compact) {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&val).unwrap_or(compact)
                );
            } else {
                println!("{compact}");
            }
        }
        CliCommand::Replay { path, options } => {
            let replay = match tank_arena::TtrepReplay::load_from_file(&path) {
                Ok(r) => r,
                Err(err) => {
                    eprintln!("error: cannot read `{}`: {err}", path.display());
                    process::exit(1);
                }
            };
            let stdout = std::io::stdout();
            let mut out = std::io::BufWriter::new(stdout.lock());
            if let Err(err) = tank_arena::replay_dump::dump_replay(&replay, &options, &mut out) {
                if err == tank_arena::replay_dump::OUTPUT_CLOSED {
                    process::exit(0);
                }
                eprintln!("error: {err}");
                process::exit(1);
            }
            use std::io::Write as _;
            if let Err(err) = out.flush() {
                if err.kind() == std::io::ErrorKind::BrokenPipe {
                    process::exit(0);
                }
                eprintln!("error: {err}");
                process::exit(1);
            }
        }
        CliCommand::Connect {
            config,
            json_stdout,
        } => {
            let report = match run_connect(&config) {
                Ok(r) => r,
                Err(err) => {
                    eprintln!("error: {err}");
                    process::exit(1);
                }
            };
            if json_stdout {
                match serde_json::to_string(&report) {
                    Ok(line) => println!("{line}"),
                    Err(err) => {
                        eprintln!("error: failed to serialize connect report json: {err}");
                        process::exit(1);
                    }
                }
            } else {
                println!("{}", ThinkingBudget::new(config.timeout_ms));
                println!(
                    "tank_arena connect | url={} room={} slot={} rounds={} ticks={} timeouts={} scores={:?}",
                    report.ws_url,
                    report.room,
                    report.slot,
                    report.rounds_completed,
                    report.ticks_simulated,
                    report.bot_timeouts,
                    report.scores
                );
            }
        }
        CliCommand::Progress { report } => {
            let ledger = training_ledger();
            let written = match report {
                Some((percent, note)) => ledger.record_progress(percent, &note),
                None => ledger.start_clock().and_then(|()| ledger.write_diary()),
            };
            if let Err(err) = written {
                eprintln!("error: {err}");
                process::exit(1);
            }
            print_status(&ledger);
        }
        CliCommand::Overview { roots, out, all, watch, open } => run_overview(roots, out, all, watch, open),
        CliCommand::Budget { json_stdout } => {
            let ledger = training_ledger();
            if let Err(err) = ledger.start_clock() {
                eprintln!("error: {err}");
                process::exit(1);
            }
            if json_stdout {
                println!("{}", serde_json::to_string(&ledger.status()).expect("status JSON"));
            } else {
                print_status(&ledger);
            }
        }
        CliCommand::Arena {
            mut config,
            json_stdout,
        } => {
            let ledger = match Ledger::find() {
                Ok(l) => l,
                Err(err) => {
                    eprintln!("error: {err}");
                    process::exit(2);
                }
            };
            let ticket = match &ledger {
                Some(l) => match l.begin_game(&game_start(&config)) {
                    Ok(t) => Some(t),
                    Err(err) => {
                        eprintln!("error: {err}");
                        process::exit(3);
                    }
                },
                None => None,
            };
            let own_folder = config.bot_stderr_dir.is_none();
            if let Some(l) = &ledger {
                config.stop_deadline_unix_ms = l.deadline_ms();
            }
            if let (Some(l), Some(t), true) = (&ledger, &ticket, own_folder) {
                config.bot_stderr_dir = Some(l.stderr_dir(t));
            }
            if let Some(dir) = &config.bot_stderr_dir {
                if let Err(err) = std::fs::create_dir_all(dir) {
                    eprintln!("error: cannot create {}: {err}", dir.display());
                    process::exit(2);
                }
            }
            let outcome = run_arena(&config);
            if let Some(dir) = &config.bot_stderr_dir {
                report_bot_stderr(dir, config.bots.len(), own_folder);
            }
            if let (Some(l), Some(t)) = (&ledger, ticket) {
                if let Err(err) = l.finish_game(t, &game_end(&outcome)) {
                    eprintln!("warning: ledger: {err}");
                }
            }
            let result = match outcome {
                Ok(r) => r,
                Err(err) => {
                    eprintln!("error: {err}");
                    process::exit(1);
                }
            };

            if json_stdout {
                // The full capture has already been written to --telemetry (if requested).
                let mut report = result.telemetry;
                report.pre_death_2s.clear();
                report.round_details.clear();
                let mut summary = serde_json::to_value(&report).expect("telemetry JSON");
                summary.as_object_mut().unwrap().remove("pre_death_2s");
                summary.as_object_mut().unwrap().remove("round_details");
                match serde_json::to_string(&summary) {
                    Ok(line) => println!("{line}"),
                    Err(err) => {
                        eprintln!("error: failed to serialize telemetry json: {err}");
                        process::exit(1);
                    }
                }
            } else {
                let t = &result.telemetry;
                println!("effective_rules: {}", t.effective_rules);
                println!("{}", ThinkingBudget::new(config.timeout_ms));
                println!(
                    "tank_arena pure-4399 | seed={} rounds={} ticks={} (avg {:.1}/round) draws={}",
                    t.seed, t.rounds, t.total_ticks, t.avg_round_ticks, t.draws
                );
                for s in &t.per_slot {
                    println!(
                        "  [{}] {:<12} ({}) | wins={} kills={} deaths={} suicides={} shots={} crates={} timeouts={} invalid={} crashed_at={:?} lat={:.2}ms (max {:.2}ms)",
                        s.slot,
                        s.name,
                        s.kind,
                        s.wins,
                        s.kills,
                        s.deaths,
                        s.suicides,
                        s.shots_fired,
                        s.crates_picked,
                        s.timeouts, s.invalid_replies, s.crashed_at,
                        s.avg_latency_ms,
                        s.max_latency_ms
                    );
                }
                if let Some(ref p) = config.replay_path {
                    println!(
                        "  replay saved: {} (round {}, {} ticks)",
                        p.display(),
                        result.replay_round,
                        result.replay.total_ticks
                    );
                }
                if let Some(ref p) = config.telemetry_path {
                    println!("  telemetry saved: {}", p.display());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_maze_matches_replay_and_snapshot_limits() {
        assert_eq!(parse_maze_dims("256x16").unwrap(),(256,16));
        assert!(parse_maze_dims("65x64").is_err());
        assert!(parse_maze_dims("257x1").is_err());
        assert!(parse_maze_dims("0x9").is_err());
    }

    #[test]
    fn cli_connect_reads_and_checks_a_portrait_file() {
        let dir = std::env::temp_dir().join(format!("arena-portrait-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("bot.jpg");
        let jpeg = tank_net::stand_in_jpeg(144, 192, 1);
        std::fs::write(&good, &jpeg).unwrap();
        let bad = dir.join("bot.svg");
        std::fs::write(&bad, b"<svg/>").unwrap();
        // A small file that claims a picture too big to decode is refused like a bad one.
        let huge = dir.join("huge.jpg");
        std::fs::write(&huge, tank_net::stand_in_jpeg(u16::MAX, u16::MAX, 1)).unwrap();
        let args = |file: &std::path::Path| -> Vec<String> {
            ["connect", "--server", "x:1", "--room", "r", "--bot", "laika", "--portrait"]
                .into_iter()
                .map(String::from)
                .chain([file.display().to_string()])
                .collect()
        };
        match parse_args_from(args(&good)).unwrap() {
            CliCommand::Connect { config, .. } => assert_eq!(config.portrait.as_deref(), Some(&jpeg[..])),
            _ => panic!("expected Connect command"),
        }
        assert!(parse_args_from(args(&bad)).is_err());
        assert!(parse_args_from(args(&huge)).is_err());
        assert!(parse_args_from(args(&dir.join("missing.png"))).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_connect_parses_defaults_and_flags() {
        let cmd = parse_args_from(
            [
                "connect",
                "--server",
                "127.0.0.1:18080",
                "--room",
                "room1",
                "--bot",
                "cmd:python my_bot.py",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        )
        .unwrap();

        match cmd {
            CliCommand::Connect {
                config,
                json_stdout,
            } => {
                assert_eq!(config.server, "127.0.0.1:18080");
                assert_eq!(config.room, "room1");
                assert_eq!(config.bot, BotSpec::Command("python my_bot.py".to_string()));
                assert_eq!(config.name, None);
                assert_eq!(config.timeout_ms, 25);
                assert!(config.auto_ready);
                assert_eq!(config.max_rounds, None);
                assert!(!json_stdout);
            }
            _ => panic!("expected Connect command"),
        }

        let custom = parse_args_from(
            [
                "connect",
                "--server",
                "ws://localhost:18080/ws",
                "--room",
                "r2",
                "--bot",
                "laika",
                "--name",
                "MyLaika",
                "--timeout-ms",
                "15",
                "--rounds",
                "3",
                "--no-ready",
                "--json",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        )
        .unwrap();

        match custom {
            CliCommand::Connect {
                config,
                json_stdout,
            } => {
                assert_eq!(config.name.as_deref(), Some("MyLaika"));
                assert_eq!(config.timeout_ms, 15);
                assert!(!config.auto_ready);
                assert_eq!(config.max_rounds, Some(3));
                assert!(json_stdout);
            }
            _ => panic!("expected Connect command"),
        }

        assert!(parse_args_from(
            ["connect", "--server", "127.0.0.1:18080", "--room", "r1"]
                .into_iter()
                .map(String::from)
                .collect()
        )
        .is_err());
    }

    #[test]
    fn cli_team_2v2_flag_is_alias_for_teams_0_0_1_1() {
        let cmd = parse_args_from(
            [
                "--bot",
                "laika",
                "--bot",
                "laika",
                "--bot",
                "laika",
                "--bot",
                "laika",
                "--team-2v2",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        )
        .unwrap();

        match cmd {
            CliCommand::Arena { config, .. } => {
                assert_eq!(config.teams, Some(vec![0, 0, 1, 1]));
                assert!(!config.team_2v2);
            }
            _ => panic!("expected Arena command"),
        }
    }
}
