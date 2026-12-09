//! Pure 4399 v4.0 headless Bot SDK Arena CLI (`tank_arena`).
#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process;

use tank_arena::{
    parse_equipment, parse_weapon, run_arena, ArenaConfig, BotSpec, SDK_PROTOCOL_VERSION,
};
use tank_core::{EquipmentKind, MazeOptions, WeaponKind};

fn print_help() {
    println!(
        "tank_arena — Pure 4399 v4.0 Headless Bot SDK Arena (Protocol v{SDK_PROTOCOL_VERSION})

USAGE:
  tank_arena [OPTIONS]
  tank_arena rules [--json]

SUBCOMMANDS:
  rules [--json]              Print authoritative machine-readable 4399 physics & weapon rules JSON

OPTIONS:
  --bot <SPEC>                Repeatable (2..=16): `laika` | `master` | `sniper` | `rusher` | `trapper` | `dummy` | `cmd:<COMMAND>`
  --name <NAME>               Repeatable display name per slot (defaults to Laika1/Bot1/etc.)
  --seed <u64>                Initial RNG seed (default: 4399; round r uses seed + r)
  --rounds <usize>            Number of rounds to run (default: 1)
  --max-ticks <u64>           Max ticks per round at 25 Hz (default: 1500)
  --maze <W>x<H>              Fixed maze grid dimensions, e.g. 5x5, 7x5
  --open-dead-ends            Open dead ends when using --maze
  --crate-max <usize>         Max simultaneous crates, 0..=10 (default: 3)
  --crate-interval <f64>      Crate spawn interval multiplier, 0.05..=2.0 (default: 1.0)
  --brawl-crates              Enable extra crate spawns every 50 ticks after first wave (matches Brawl mode)
  --timeout-ms <u64>          Subprocess bot per-tick timeout in ms (default: 100)
  --start-weapon <SLOT>:<W>   Repeatable: bullet|laser|frag|gatling|homing|remote|rc_missile|death_ray|mine
  --start-equip <SLOT>:<E>    Repeatable: shield|el_toro|none
  --spread-spawns             Spread initial tank spawns maximally across maze cells
  --team-2v2                  Enable 2v2 team mode (requires 4 bots: slots 0&1 Red vs slots 2&3 Blue)
  --teams <T0,T1,...>         Arbitrary custom team IDs per slot (e.g. 0,1,1 for 1v2; 0,0,1,1,1 for 2v3; 0,0,1,1,2,2 for 2v2v2)
  --spawn-crate-at-start      Attempt to spawn one crate at tick 0 of each round
  --replay <PATH>             Save .ttrep v1 replay (round 1 if --rounds 1, else most action-packed round)
  --telemetry <PATH>          Write full JSON TelemetryReport to file
  --json                      Print concise JSON telemetry summary to stdout
  -h, --help                  Show this help message"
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
    if width == 0 || height == 0 {
        return Err(format!("maze dimensions must be > 0, got `{raw}`"));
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

struct CliArgs {
    config: ArenaConfig,
    json_stdout: bool,
    show_help: bool,
    print_rules: bool,
}

fn parse_args() -> Result<CliArgs, String> {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    if raw_args.first().map(String::as_str) == Some("rules") {
        let mut pretty_or_compact = false;
        for arg in raw_args.iter().skip(1) {
            match arg.as_str() {
                "--json" => pretty_or_compact = true,
                "-h" | "--help" => {
                    return Ok(CliArgs {
                        config: ArenaConfig::default(),
                        json_stdout: false,
                        show_help: true,
                        print_rules: false,
                    });
                }
                other => {
                    return Err(format!(
                        "unknown argument `{other}` for `rules` (expected optional `--json`)"
                    ));
                }
            }
        }
        return Ok(CliArgs {
            config: ArenaConfig::default(),
            json_stdout: pretty_or_compact,
            show_help: false,
            print_rules: true,
        });
    }

    let mut args = raw_args.into_iter();
    let mut config = ArenaConfig {
        bots: Vec::new(),
        ..ArenaConfig::default()
    };
    let mut maze_dims: Option<(u32, u32)> = None;
    let mut open_dead_ends = false;
    let mut json_stdout = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                return Ok(CliArgs {
                    config,
                    json_stdout,
                    show_help: true,
                    print_rules: false,
                });
            }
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
            "--crate-max" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--crate-max requires a usize value".to_string())?;
                config.crate_max = val
                    .parse()
                    .map_err(|_| format!("invalid --crate-max `{val}`"))?;
            }
            "--crate-interval" => {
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
                config.team_2v2 = true;
            }
            "--teams" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--teams requires comma-separated team IDs, e.g. 0,1,1".to_string())?;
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
            "--json" => {
                json_stdout = true;
            }
            other => {
                return Err(format!("unknown argument `{other}` (use --help for usage)"));
            }
        }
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

    Ok(CliArgs {
        config,
        json_stdout,
        show_help: false,
        print_rules: false,
    })
}

fn main() {
    let cli = match parse_args() {
        Ok(c) => c,
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    };

    if cli.show_help {
        print_help();
        return;
    }

    if cli.print_rules {
        let compact = tank_core::rules::rules_json();
        if cli.json_stdout {
            println!("{compact}");
        } else if let Ok(val) = serde_json::from_str::<serde_json::Value>(&compact) {
            println!(
                "{}",
                serde_json::to_string_pretty(&val).unwrap_or(compact)
            );
        } else {
            println!("{compact}");
        }
        return;
    }

    let result = match run_arena(&cli.config) {
        Ok(r) => r,
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(1);
        }
    };

    if cli.json_stdout {
        match serde_json::to_string(&result.telemetry) {
            Ok(line) => println!("{line}"),
            Err(err) => {
                eprintln!("error: failed to serialize telemetry json: {err}");
                process::exit(1);
            }
        }
    } else {
        let t = &result.telemetry;
        println!(
            "tank_arena pure-4399 | seed={} rounds={} ticks={} (avg {:.1}/round) draws={}",
            t.seed, t.rounds, t.total_ticks, t.avg_round_ticks, t.draws
        );
        for s in &t.per_slot {
            println!(
                "  [{}] {:<12} ({}) | wins={} kills={} deaths={} suicides={} shots={} crates={} timeouts={} lat={:.2}ms (max {:.2}ms)",
                s.slot,
                s.name,
                s.kind,
                s.wins,
                s.kills,
                s.deaths,
                s.suicides,
                s.shots_fired,
                s.crates_picked,
                s.timeouts,
                s.avg_latency_ms,
                s.max_latency_ms
            );
        }
        if let Some(ref p) = cli.config.replay_path {
            println!(
                "  replay saved: {} (round {}, {} ticks)",
                p.display(),
                result.replay_round,
                result.replay.total_ticks
            );
        }
        if let Some(ref p) = cli.config.telemetry_path {
            println!("  telemetry saved: {}", p.display());
        }
    }
}
