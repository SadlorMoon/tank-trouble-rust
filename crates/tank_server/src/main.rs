//! CLI entry point for the pure-4399 authoritative WebSocket server.

#![forbid(unsafe_code)]

use std::env;
use std::path::{Path, PathBuf};
use std::process;

use tank_server::{run_server, ServerConfig};

fn print_help() {
    let defaults = ServerConfig::default();
    println!(
        "tank_server — Pure 4399 TankTrouble unified HTTP + 25Hz WebSocket server\n\n\
         USAGE:\n\
         \ttank_server [OPTIONS]\n\n\
         OPTIONS:\n\
         \t--bind <addr>          HTTP & WebSocket listen address (default: {})\n\
         \t--max-rooms <N>        Maximum concurrent rooms (default: {})\n\
         \t--max-ws-clients <N>   Maximum concurrent WebSocket clients (default: {})\n\
         \t--tick-hz <N>          Authoritative simulation tick rate in Hz (default: {})\n\
         \t--web-dir <path>       Serve web/mobile client files from directory (auto: ./web if index.html exists)\n\
         \t-h, --help             Print this help message",
        defaults.bind_addr, defaults.max_rooms, defaults.max_ws_clients, defaults.tick_hz
    );
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Option<ServerConfig>, String> {
    let mut cfg = ServerConfig::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--bind" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--bind requires an address argument".to_string())?;
                cfg.bind_addr = val;
            }
            "--max-rooms" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--max-rooms requires a positive integer".to_string())?;
                let parsed: usize = val
                    .parse()
                    .map_err(|_| format!("invalid --max-rooms value: {val}"))?;
                if parsed == 0 {
                    return Err("--max-rooms must be >= 1".to_string());
                }
                cfg.max_rooms = parsed;
            }
            "--max-ws-clients" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--max-ws-clients requires a positive integer".to_string())?;
                let parsed: usize = val
                    .parse()
                    .map_err(|_| format!("invalid --max-ws-clients value: {val}"))?;
                if parsed == 0 {
                    return Err("--max-ws-clients must be >= 1".to_string());
                }
                cfg.max_ws_clients = parsed;
            }
            "--tick-hz" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--tick-hz requires a positive integer".to_string())?;
                let parsed: u32 = val
                    .parse()
                    .map_err(|_| format!("invalid --tick-hz value: {val}"))?;
                if parsed == 0 {
                    return Err("--tick-hz must be >= 1".to_string());
                }
                cfg.tick_hz = parsed;
            }
            "--web-dir" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--web-dir requires a directory path".to_string())?;
                cfg.web_dir = Some(PathBuf::from(val));
            }
            other => {
                return Err(format!("unknown argument: {other} (use --help for usage)"));
            }
        }
    }
    Ok(Some(cfg))
}

#[tokio::main]
async fn main() {
    let mut config = match parse_args(env::args().skip(1)) {
        Ok(Some(cfg)) => cfg,
        Ok(None) => {
            print_help();
            return;
        }
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    };

    if config.web_dir.is_none() && Path::new("web").join("index.html").is_file() {
        config.web_dir = Some(PathBuf::from("web"));
    }
    config.auto_record_replays = true;

    if let Err(err) = run_server(config).await {
        eprintln!("server error: {err}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_args_parse_defaults_custom_and_help() {
        assert_eq!(
            parse_args(Vec::<String>::new()).unwrap(),
            Some(ServerConfig {
                bind_addr: "0.0.0.0:18080".to_string(),
                max_rooms: 64,
                max_ws_clients: 256,
                tick_hz: 25,
                web_dir: None,
                auto_record_replays: false,
            })
        );
        assert_eq!(
            parse_args(
                [
                    "--bind",
                    "127.0.0.1:9999",
                    "--max-rooms",
                    "16",
                    "--max-ws-clients",
                    "128",
                    "--tick-hz",
                    "50",
                    "--web-dir",
                    "web",
                ]
                .into_iter()
                .map(String::from)
            )
            .unwrap(),
            Some(ServerConfig {
                bind_addr: "127.0.0.1:9999".to_string(),
                max_rooms: 16,
                max_ws_clients: 128,
                tick_hz: 50,
                web_dir: Some(PathBuf::from("web")),
                auto_record_replays: false,
            })
        );
        assert_eq!(parse_args(["--help".to_string()]).unwrap(), None);
        assert_eq!(parse_args(["-h".to_string()]).unwrap(), None);
        assert!(parse_args(["--tick-hz".to_string(), "0".to_string()]).is_err());
        assert!(parse_args(["--web-dir".to_string()]).is_err());
        assert!(parse_args(["--unknown".to_string()]).is_err());
    }
}
