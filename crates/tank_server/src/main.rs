//! CLI binary entrypoint for the TankTrouble deterministic Arena WebSocket server.

#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process;

use tank_core::config::TICK_HZ;
use tank_net::DEFAULT_SERVER_PORT;
use tank_server::{run_server, ServerConfig};

fn print_usage() {
    println!(
        "TankTrouble Arena Authoritative WebSocket + HTTP API Server\n\
         \n\
         USAGE:\n\
             tank_server [OPTIONS]\n\
         \n\
         OPTIONS:\n\
             --bind <ADDR>        Listen address (default: 0.0.0.0:{DEFAULT_SERVER_PORT})\n\
             --max-rooms <N>      Maximum concurrent rooms (default: 64)\n\
             --tick-hz <N>        Authoritative simulation tick rate in Hz (default: {TICK_HZ})\n\
             --data-dir <PATH>    Directory for ladder.json and replays/*.ttrep (default: data/server)\n\
             --record-replays     Automatically record .ttrep replays on round completion / match end\n\
             -h, --help           Show this help message and exit"
    );
}

fn parse_args() -> Result<Option<ServerConfig>, String> {
    let mut cfg = ServerConfig {
        data_dir: Some(PathBuf::from("data/server")),
        ..ServerConfig::default()
    };
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(None);
            }
            "--bind" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--bind requires an <ADDR> value (e.g. 0.0.0.0:18080)".to_string())?;
                cfg.bind_addr = val;
            }
            "--max-rooms" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--max-rooms requires a positive integer".to_string())?;
                let parsed: usize = val
                    .parse()
                    .map_err(|_| format!("invalid --max-rooms value: '{val}'"))?;
                if parsed == 0 {
                    return Err("--max-rooms must be >= 1".into());
                }
                cfg.max_rooms = parsed;
            }
            "--tick-hz" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--tick-hz requires a positive integer".to_string())?;
                let parsed: u32 = val
                    .parse()
                    .map_err(|_| format!("invalid --tick-hz value: '{val}'"))?;
                if parsed == 0 || parsed > 250 {
                    return Err("--tick-hz must be between 1 and 250".into());
                }
                cfg.tick_hz = parsed;
            }
            "--data-dir" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--data-dir requires a <PATH> value".to_string())?;
                if val.trim().is_empty() {
                    return Err("--data-dir must not be empty".into());
                }
                cfg.data_dir = Some(PathBuf::from(val));
            }
            "--record-replays" => {
                cfg.record_replays = true;
            }
            other => {
                return Err(format!("unknown argument: '{other}' (use --help for usage)"));
            }
        }
    }

    Ok(Some(cfg))
}

#[tokio::main]
async fn main() {
    let config = match parse_args() {
        Ok(Some(cfg)) => cfg,
        Ok(None) => return,
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    };

    if let Err(err) = run_server(config).await {
        eprintln!("[tank_server] fatal server error: {err}");
        process::exit(1);
    }
}
