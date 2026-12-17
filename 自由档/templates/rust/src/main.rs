//! Standalone Rust Bot Starter wired to sdk/tank_sim.dll (Tank Trouble Pure-4399 SDK v1).
//!
//! Build release binary:
//!   cd templates/rust && cargo build --release && cd ../..
//! Run directly:
//!   ./bin/tank_arena.exe --bot "cmd:templates/rust/target/release/my_4399_bot.exe" --bot laika --rounds 5
//! When freezing: copy sdk/tank_sim.dll beside your compiled .exe in your bot directory.

mod protocol;
mod sim_client;

use std::io::{self, BufRead, BufWriter, Write};

use protocol::{BotAction, TickObservation};
use sim_client::SimClient;

fn main() -> io::Result<()> {
    // Load & warm up the zero-cheat native simulator once at startup (~0.03 ms/call).
    let sim = SimClient::new(None).expect("failed to load tank_sim library");
    let _rules = sim.rules();

    let stdin = io::stdin();
    let mut out = BufWriter::new(io::stdout().lock());
    let mut prev_fire = false;

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(obs) = serde_json::from_str::<TickObservation>(&line) else {
            continue;
        };
        if obs.msg_type == "end" {
            break;
        }
        if obs.msg_type != "tick" {
            continue;
        }

        let mut action = BotAction {
            round: Some(obs.round),
            tick: Some(obs.tick),
            thought: Some(String::new()),
            ..Default::default()
        };

        // Private self-only fields (live_bullets, my_frag, gatling, my_rc_missile, etc.) live in obs.me.
        let me = &obs.me;
        if !me.alive {
            prev_fire = false;
            serde_json::to_writer(&mut out, &action)?;
            out.write_all(b"\n")?;
            out.flush()?;
            continue;
        }

        // Load visible observation into the simulator (supports trace_bullet / probe_raw / step_n).
        let _ = sim.load_obs(&line);

        // Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
        if me.team.is_some() && obs.tick == 0 {
            action.say = Some("ready".to_string());
        }
        let _inbox = &obs.team_msgs;

        // Minimal placeholder movement (not a strategy): turn toward nearest enemy & safety-check shot.
        let target = obs
            .tanks
            .iter()
            .filter(|t| t.alive && t.id != obs.my_id && (me.team.is_none() || t.team != me.team))
            .min_by(|a, b| {
                let da = (a.x - me.x).hypot(a.y - me.y);
                let db = (b.x - me.x).hypot(b.y - me.y);
                da.total_cmp(&db)
            });

        if let Some(t) = target {
            let dx = t.x - me.x;
            let dy = t.y - me.y;
            // Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
            let goal_deg = dx.atan2(-dy).to_degrees().rem_euclid(360.0);
            let diff = (goal_deg - me.angle + 180.0).rem_euclid(360.0) - 180.0;
            action.left = diff < -6.0;
            action.right = diff > 6.0;
            action.forward = diff.abs() < 40.0;

            let mut safe_shot = false;
            if diff.abs() < 12.0 && !prev_fire {
                let scale = obs.maze.scale.max(1.0);
                let rad = me.angle.to_radians();
                let muzzle = 0.28125 * scale;
                let speed = 0.09 * scale;
                // trace_bullet_hit models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
                if let Ok(tr_raw) = sim.trace_bullet_hit(
                    me.x + rad.sin() * muzzle,
                    me.y - rad.cos() * muzzle,
                    rad.sin() * speed,
                    -rad.cos() * speed,
                    obs.my_id as i32,
                    60,
                    250,
                ) {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&tr_raw) {
                        safe_shot = v.get("hit_tank").and_then(|h| h.as_u64()) != Some(obs.my_id as u64);
                    }
                }
            }
            action.fire = safe_shot;
            action.thought = Some((if safe_shot { "试射" } else { "接敌" }).to_string());
            prev_fire = safe_shot;
        } else {
            prev_fire = false;
        }

        serde_json::to_writer(&mut out, &action)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}
