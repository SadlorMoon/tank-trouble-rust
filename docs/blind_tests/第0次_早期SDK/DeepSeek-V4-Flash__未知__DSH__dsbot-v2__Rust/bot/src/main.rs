//! Pure-4399 v4.0 high-performance bot.
#![forbid(unsafe_code)]

use std::io::{self, BufRead, BufWriter, Write};

mod bot;
mod geom;
mod maze;
mod protocol;
mod sim;

use protocol::{BotAction, TickObservation};

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::with_capacity(1 << 16, stdin.lock());
    let mut writer = BufWriter::with_capacity(1 << 16, stdout.lock());
    let mut line = String::with_capacity(16384);
    let mut brain = bot::Bot::new();
    let log_path = std::env::var("TT_LOG").ok();
    let mut log = log_path.and_then(|p| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .ok()
    });

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains("\"type\":\"end\"") || trimmed.contains("\"type\": \"end\"") {
            // end message
            break;
        }
        let mut parsed: Option<TickObservation> = None;
        let action = match serde_json::from_str::<TickObservation>(trimmed) {
            Ok(obs) => {
                let a = brain.decide(&obs);
                if let Some(f) = log.as_mut() {
                    let _ = writeln!(
                        f,
                        "{{\"obs\":{},\"act\":{},\"dbg\":{}}}",
                        trimmed,
                        serde_json::to_string(&a).unwrap_or_default(),
                        serde_json::to_string(&brain.dbg).unwrap_or_default()
                    );
                    let _ = f.flush();
                }
                parsed = Some(obs);
                a
            }
            Err(_) => BotAction::default(),
        };
        let _ = parsed;
        if serde_json::to_writer(&mut writer, &action).is_err() {
            break;
        }
        if writer.write_all(b"\n").is_err() || writer.flush().is_err() {
            break;
        }
    }
}
