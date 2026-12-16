#![forbid(unsafe_code)]

mod bot;
mod geom;
mod protocol;
mod sim;
mod world;

use protocol::{BotAction, TickObservation};
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufWriter, Write};

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut line = String::with_capacity(16384);
    let mut bot = bot::Bot::new();
    let trace_path = std::env::var("QWEN_TRACE").ok();
    let mut trace = trace_path.as_ref().and_then(|p| OpenOptions::new().create(true).append(true).open(p).ok());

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
            break;
        }
        let action = match serde_json::from_str::<TickObservation>(trimmed) {
            Ok(obs) => {
                let t0 = std::time::Instant::now();
                let act = bot.decide(&obs);
                let us = t0.elapsed().as_micros();
                if let Some(f) = trace.as_mut() {
                    let bs: Vec<String> = obs
                        .bullets
                        .iter()
                        .map(|b| format!("{}:{:.1},{:.1},{:.2},{:.2}", b.owner, b.x, b.y, b.vx, b.vy))
                        .collect();
                    let _ = writeln!(
                        f,
                        "R{} T{} us={} ph={} sc={:.1} me={:.2},{:.2},{:.1} alive={} w={} lb={} act={}{}{}{}{} plan={} fire={} stay={} bl=[{}]",
                        obs.round, obs.tick, us, obs.phase, obs.maze.scale, obs.me.x, obs.me.y, obs.me.angle, obs.me.alive,
                        obs.me.weapon, obs.me.live_bullets,
                        act.forward as u8, act.backward as u8, act.left as u8, act.right as u8, act.fire as u8,
                        bot.dbg_base, bot.dbg_fire, bot.dbg_stay,
                        bs.join(" | ")
                    );
                }
                act
            }
            Err(_) => BotAction::default(),
        };
        if serde_json::to_writer(&mut writer, &action).is_err() {
            break;
        }
        if writer.write_all(b"\n").is_err() || writer.flush().is_err() {
            break;
        }
    }
}
