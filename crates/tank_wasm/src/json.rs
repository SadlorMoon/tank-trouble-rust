//! Zero-dependency JSON writer for render snapshots, net events, and replay metadata.

use std::fmt::Write as _;

use tank_core::special::{DEATHRAYLIFETIME, DEATHRAYWARMUPTIME};
use tank_core::{
    Battle, EquipmentKind, EquipmentSnapshot, ProjectileKind, RoundPhase, SimEvent, TankId,
    ToroPhase, WeaponKind,
};
use tank_net::{LobbySeat, RoomConfig, SeatRole};

use crate::tracker::FrameTracker;

pub fn push_escaped_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[inline]
pub fn push_f64(out: &mut String, v: f64) {
    if !v.is_finite() || v == 0.0 {
        out.push('0');
    } else {
        let _ = write!(out, "{v}");
    }
}

#[inline]
pub fn push_opt_usize(out: &mut String, v: Option<usize>) {
    match v {
        Some(n) => {
            let _ = write!(out, "{n}");
        }
        None => out.push_str("null"),
    }
}

#[inline]
pub fn push_opt_u32(out: &mut String, v: Option<u32>) {
    match v {
        Some(n) => {
            let _ = write!(out, "{n}");
        }
        None => out.push_str("null"),
    }
}

#[inline]
pub fn push_opt_str(out: &mut String, v: Option<&str>) {
    match v {
        Some(s) => push_escaped_str(out, s),
        None => out.push_str("null"),
    }
}

pub const fn weapon_key(weapon: WeaponKind) -> &'static str {
    match weapon {
        WeaponKind::Bullet => "bullet",
        WeaponKind::Laser => "laser",
        WeaponKind::Frag => "frag",
        WeaponKind::Gatling => "gatling",
        WeaponKind::Homing => "homing",
        WeaponKind::RcMissile => "remote",
        WeaponKind::DeathRay => "death_ray",
        WeaponKind::Mine => "mine",
    }
}

pub const fn projectile_kind_key(kind: ProjectileKind) -> &'static str {
    match kind {
        ProjectileKind::FragBomb => "frag",
        ProjectileKind::Fragment => "fragment",
        ProjectileKind::Gatling => "gatling",
        ProjectileKind::Homing => "homing",
        ProjectileKind::RcMissile => "remote",
    }
}

pub const fn seat_role_key(role: SeatRole) -> &'static str {
    match role {
        SeatRole::Human => "human",
        SeatRole::BotBridge => "bot_bridge",
        SeatRole::ServerLaika => "server_laika",
        SeatRole::Spectator => "spectator",
    }
}

pub struct NetEventView<'a> {
    pub event_type: &'a str,
    pub desync: bool,
    pub reconnect_token: u64,
    pub your_slot: Option<u8>,
    pub is_host: bool,
    pub room_id: &'a str,
    pub server_tick: u64,
    pub client_time_ms: u64,
    pub code: u16,
    pub message: &'a str,
    pub config: RoomConfig,
    pub seats: &'a [LobbySeat],
}

pub fn write_net_event_json(out: &mut String, ev: &NetEventView<'_>) {
    out.clear();
    out.push_str("{\"type\":");
    push_escaped_str(out, ev.event_type);
    let _ = write!(
        out,
        ",\"desync\":{},\"reconnect_token\":\"{}\",\"your_slot\":",
        ev.desync, ev.reconnect_token
    );
    push_opt_usize(out, ev.your_slot.map(usize::from));
    let _ = write!(out, ",\"is_host\":{},\"room_id\":", ev.is_host);
    push_escaped_str(out, ev.room_id);
    let _ = write!(
        out,
        ",\"server_tick\":{},\"client_time_ms\":{},\"code\":{},\"message\":",
        ev.server_tick, ev.client_time_ms, ev.code
    );
    push_escaped_str(out, ev.message);
    let _ = write!(
        out,
        ",\"config\":{{\"max_tanks\":{},\"max_bullets\":{},\"brawl_mode\":{},\"large_maze\":{},\"team_2v2\":{}}},\"seats\":[",
        ev.config.max_tanks,
        ev.config.max_bullets,
        ev.config.brawl_mode,
        ev.config.large_maze,
        ev.config.team_2v2
    );
    for (i, seat) in ev.seats.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"slot\":{},\"occupied\":{},\"connected\":{},\"role\":",
            seat.slot, seat.occupied, seat.connected
        );
        push_escaped_str(out, seat_role_key(seat.role));
        let _ = write!(out, ",\"ready\":{},\"name\":", seat.ready);
        push_escaped_str(out, &seat.name);
        out.push_str(",\"team\":");
        push_opt_usize(out, seat.team.map(usize::from));
        out.push('}');
    }
    out.push_str("]}");
}

pub struct ReplayInfoView<'a> {
    pub loaded: bool,
    pub seed: u64,
    pub tank_count: u8,
    pub total_ticks: u32,
    pub current_tick: u32,
    pub takeover: bool,
    pub takeover_slot: Option<usize>,
    pub takeover_origin_tick: u32,
    pub names: &'a [String],
    pub kill_ticks: &'a [u32],
    pub scores: &'a [u64],
}

pub fn write_replay_info_json(out: &mut String, info: &ReplayInfoView<'_>) {
    out.clear();
    let _ = write!(
        out,
        "{{\"loaded\":{},\"seed\":\"{}\",\"tank_count\":{},\"total_ticks\":{},\"current_tick\":{},\"takeover\":{},\"takeover_slot\":",
        info.loaded,
        info.seed,
        info.tank_count,
        info.total_ticks,
        info.current_tick,
        info.takeover
    );
    push_opt_usize(out, info.takeover_slot);
    let _ = write!(
        out,
        ",\"takeover_origin_tick\":{},\"names\":[",
        info.takeover_origin_tick
    );
    for (i, name) in info.names.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_escaped_str(out, name);
    }
    out.push_str("],\"kill_ticks\":[");
    for (i, &t) in info.kill_ticks.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{t}");
    }
    out.push_str("],\"scores\":[");
    for (i, &s) in info.scores.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{s}");
    }
    out.push_str("]}");
}

pub fn write_invalid_snapshot_json(out: &mut String) {
    out.clear();
    out.push_str("{\"valid\":false}");
}

#[allow(clippy::too_many_arguments)]
pub fn write_render_snapshot_json(
    out: &mut String,
    battle: &Battle,
    tracker: &FrameTracker,
    events: &[SimEvent],
    your_slot: Option<usize>,
    names: &[String],
    ai_mask: u32,
    max_bullets: usize,
    brawl_mode: bool,
    laika_action: &str,
) {
    out.clear();
    let snap = &tracker.curr;
    let (dim_w, dim_h) = snap.dimensions();
    let phase_str = match snap.phase() {
        RoundPhase::Playing => "playing",
        RoundPhase::Aftermath { .. } | RoundPhase::Frozen { .. } => "ending",
        RoundPhase::Reset { .. } => "reset",
    };
    let frozen = snap.frozen();
    let eff_tick = tracker.effect_tick();
    let aftermath_ticks_left: u32 = match snap.phase() {
        RoundPhase::Aftermath { ticks_left } => u32::from(ticks_left),
        _ => 0,
    };
    let winner_slot = match snap.phase() {
        RoundPhase::Aftermath { .. } | RoundPhase::Frozen { .. } => {
            let mut alive = snap.tanks().iter().filter(|t| t.alive);
            match (alive.next(), alive.next()) {
                (Some(sole), None) => Some(sole.id),
                _ => None,
            }
        }
        RoundPhase::Playing | RoundPhase::Reset { .. } => None,
    };

    let _ = write!(
        out,
        "{{\"valid\":true,\"event_seq\":{},\"tick\":{},\"round\":{},\"phase\":\"{}\",\"end_countdown\":{},\"dimensions\":[{},{}],\"scale\":",
        tracker.event_seq,
        snap.tick(),
        snap.round_number(),
        phase_str,
        snap.end_countdown(),
        dim_w,
        dim_h
    );
    push_f64(out, snap.scale());
    out.push_str(",\"wall_thickness\":");
    push_f64(out, snap.wall_thickness());
    out.push_str(",\"your_slot\":");
    push_opt_usize(out, your_slot);
    let _ = write!(
        out,
        ",\"checksum\":\"{}\",\"names\":[",
        battle.state_checksum()
    );
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_escaped_str(out, name);
    }
    let _ = write!(
        out,
        "],\"ai_mask\":{},\"team_2v2\":{},\"has_custom_teams\":{},\"brawl_mode\":{},\"frozen\":{},\"effect_tick\":{},\"aftermath_ticks_left\":{},\"winner_slot\":",
        ai_mask,
        battle.is_team_2v2(),
        battle.custom_teams().is_some(),
        brawl_mode,
        frozen,
        eff_tick,
        aftermath_ticks_left
    );
    push_opt_usize(out, winner_slot);
    out.push_str(",\"laika_action\":");
    push_escaped_str(out, laika_action);
    out.push_str(",\"walls\":[");

    for (i, wall) in snap.wall_segments().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let a = wall.start();
        let b = wall.end();
        out.push('[');
        push_f64(out, a.x);
        out.push(',');
        push_f64(out, a.y);
        out.push(',');
        push_f64(out, b.x);
        out.push(',');
        push_f64(out, b.y);
        out.push(']');
    }

    // Tanks
    out.push_str("],\"tanks\":[");
    for (i, tank) in snap.tanks().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let prev = tracker.prev_tank(tank.id);
        let (px, py, pangle, palive) = match prev {
            Some(p) if p.alive => (p.pose.position.x, p.pose.position.y, p.pose.angle_deg, p.alive),
            Some(p) => (tank.pose.position.x, tank.pose.position.y, tank.pose.angle_deg, p.alive),
            None => (
                tank.pose.position.x,
                tank.pose.position.y,
                tank.pose.angle_deg,
                tank.alive,
            ),
        };
        let _ = write!(out, "{{\"id\":{},\"x\":", tank.id);
        push_f64(out, tank.pose.position.x);
        out.push_str(",\"y\":");
        push_f64(out, tank.pose.position.y);
        out.push_str(",\"angle\":");
        push_f64(out, tank.pose.angle_deg);
        out.push_str(",\"px\":");
        push_f64(out, px);
        out.push_str(",\"py\":");
        push_f64(out, py);
        out.push_str(",\"pangle\":");
        push_f64(out, pangle);
        let _ = write!(
            out,
            ",\"alive\":{},\"palive\":{},\"score\":{},\"weapon\":\"{}\",\"live_bullets\":{},\"max_bullets\":{},\"mines_left\":{},\"control_locked\":{},\"tank_scale\":",
            tank.alive,
            palive,
            tank.score,
            weapon_key(tank.weapon),
            tank.live_bullets,
            max_bullets,
            tank.mines_left,
            tank.control_locked
        );
        push_f64(out, tank.tank_scale);
        out.push_str(",\"turret_variant\":");
        push_opt_str(out, tracker.turret_variant(tank));
        let team = battle.team_of(tank.id).unwrap_or(tank.id as u8);
        let _ = write!(out, ",\"team\":{}}}", team);
    }

    // Bullets
    out.push_str("],\"bullets\":[");
    for (i, bullet) in snap.bullets().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let prev_pos = tracker.bullet_prev_pos(i, bullet.position);
        let _ = write!(out, "{{\"owner\":{},\"x\":", bullet.owner);
        push_f64(out, bullet.position.x);
        out.push_str(",\"y\":");
        push_f64(out, bullet.position.y);
        out.push_str(",\"px\":");
        push_f64(out, prev_pos.x);
        out.push_str(",\"py\":");
        push_f64(out, prev_pos.y);
        out.push_str(",\"vx\":");
        push_f64(out, bullet.velocity.x);
        out.push_str(",\"vy\":");
        push_f64(out, bullet.velocity.y);
        out.push('}');
    }

    // Projectiles
    out.push_str("],\"projectiles\":[");
    for (i, proj) in snap.projectiles().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let (px, py, pangle, popacity) = match tracker.projectile_prev(i) {
            Some(prev) => (prev.position.x, prev.position.y, prev.angle_deg, prev.opacity),
            None => (proj.position.x, proj.position.y, proj.angle_deg, proj.opacity),
        };
        let locked = proj.homing_active && proj.homing_target.is_some();
        let armed = match proj.kind {
            ProjectileKind::Homing => proj.homing_active,
            ProjectileKind::FragBomb
            | ProjectileKind::Fragment
            | ProjectileKind::Gatling
            | ProjectileKind::RcMissile => true,
        };
        let _ = write!(
            out,
            "{{\"kind\":\"{}\",\"owner\":{},\"x\":",
            projectile_kind_key(proj.kind),
            proj.owner
        );
        push_f64(out, proj.position.x);
        out.push_str(",\"y\":");
        push_f64(out, proj.position.y);
        out.push_str(",\"px\":");
        push_f64(out, px);
        out.push_str(",\"py\":");
        push_f64(out, py);
        out.push_str(",\"vx\":");
        push_f64(out, proj.velocity.x);
        out.push_str(",\"vy\":");
        push_f64(out, proj.velocity.y);
        out.push_str(",\"angle\":");
        push_f64(out, proj.angle_deg);
        out.push_str(",\"pangle\":");
        push_f64(out, pangle);
        let _ = write!(out, ",\"locked\":{},\"target\":", locked);
        push_opt_usize(out, proj.homing_target);
        let _ = write!(out, ",\"armed\":{},\"opacity\":", armed);
        push_f64(out, proj.opacity);
        out.push_str(",\"popacity\":");
        push_f64(out, popacity);
        out.push('}');
    }

    // Crates
    out.push_str("],\"crates\":[");
    for (i, item) in snap.crates().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let weapon = snap.crate_weapon(i).map(weapon_key);
        let equip = snap.crate_equipment(i).map(|e| match e {
            EquipmentKind::Shield => "shield",
            EquipmentKind::ElToro => "el_toro",
        });
        let pscale = tracker.prev_crate_scale(item);
        out.push_str("{\"x\":");
        push_f64(out, item.position.x);
        out.push_str(",\"y\":");
        push_f64(out, item.position.y);
        out.push_str(",\"angle\":");
        push_f64(out, item.angle_deg);
        out.push_str(",\"weapon\":");
        push_opt_str(out, weapon);
        out.push_str(",\"equip\":");
        push_opt_str(out, equip);
        let _ = write!(out, ",\"landed\":{},\"scale\":", item.landed);
        push_f64(out, item.scale);
        out.push_str(",\"pscale\":");
        push_f64(out, pscale);
        out.push('}');
    }

    // Lasers
    out.push_str("],\"lasers\":[");
    for (i, laser) in snap.lasers().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"owner\":{},\"age\":{},\"points\":[",
            laser.owner,
            tracker.laser_age(laser.owner)
        );
        for (j, pt) in laser.points.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push('[');
            push_f64(out, pt.x);
            out.push(',');
            push_f64(out, pt.y);
            out.push(']');
        }
        out.push_str("]}");
    }

    // Aimers
    out.push_str("],\"aimers\":[");
    for (i, aimer) in snap.aimers().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"owner\":{},\"points\":[", aimer.owner);
        for (j, pt) in aimer.points.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push('[');
            push_f64(out, pt.x);
            out.push(',');
            push_f64(out, pt.y);
            out.push(']');
        }
        out.push_str("]}");
    }

    // Remote signals
    out.push_str("],\"remote_signals\":[");
    for (i, sig) in snap.remote_signals().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let dx = sig.target.x - sig.source.x;
        let dy = sig.target.y - sig.source.y;
        let angle = if dx == 0.0 && dy == 0.0 {
            0.0
        } else {
            dy.atan2(dx).to_degrees() + 90.0
        };
        let _ = write!(out, "{{\"owner\":{},\"x\":", sig.owner);
        push_f64(out, sig.source.x);
        out.push_str(",\"y\":");
        push_f64(out, sig.source.y);
        out.push_str(",\"angle\":");
        push_f64(out, angle);
        out.push_str(",\"phase\":");
        push_f64(out, sig.phase);
        out.push_str(",\"tx\":");
        push_f64(out, sig.target.x);
        out.push_str(",\"ty\":");
        push_f64(out, sig.target.y);
        out.push_str(",\"diameter\":");
        push_f64(out, sig.diameter);
        out.push('}');
    }

    // Death rays
    out.push_str("],\"death_rays\":[");
    for (i, ray) in snap.death_rays().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let (phase, tick_in_phase) = if ray.warmup_left > 0 {
            ("charge", DEATHRAYWARMUPTIME.saturating_sub(ray.warmup_left))
        } else if ray.active_left > 0 {
            ("fire", DEATHRAYLIFETIME.saturating_sub(ray.active_left))
        } else {
            ("fade", DEATHRAYLIFETIME)
        };
        let end = ray.points.last().copied().unwrap_or(ray.origin);
        let angle = if ray.points.len() >= 2 {
            let d0 = ray.points[0];
            let d1 = ray.points[1];
            (d1.y - d0.y).atan2(d1.x - d0.x).to_degrees() + 90.0
        } else {
            tank_angle(snap.tanks(), ray.owner)
        };
        let _ = write!(
            out,
            "{{\"owner\":{},\"phase\":\"{}\",\"tick\":{},\"origin\":[",
            ray.owner, phase, tick_in_phase
        );
        push_f64(out, ray.origin.x);
        out.push(',');
        push_f64(out, ray.origin.y);
        out.push_str("],\"angle\":");
        push_f64(out, angle);
        out.push_str(",\"end\":[");
        push_f64(out, end.x);
        out.push(',');
        push_f64(out, end.y);
        out.push_str("],\"points\":[");
        for (j, pt) in ray.points.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push('[');
            push_f64(out, pt.x);
            out.push(',');
            push_f64(out, pt.y);
            out.push(']');
        }
        out.push_str("],\"charge_radius\":");
        push_f64(out, ray.charge_radius);
        out.push_str(",\"thickness\":");
        push_f64(out, ray.thickness);
        let _ = write!(
            out,
            ",\"warmup_left\":{},\"active_left\":{}}}",
            ray.warmup_left, ray.active_left
        );
    }

    // Mines (respect 4399 visibility: settled invisible mines have opacity == 0.0,
    // filter opacity <= 0.0 so clients never leak cloaked mine coordinates!)
    out.push_str("],\"mines\":[");
    let mut emitted_mines = 0usize;
    for (i, mine) in snap.mines().iter().enumerate() {
        if mine.opacity <= 0.0 {
            continue;
        }
        if emitted_mines > 0 {
            out.push(',');
        }
        emitted_mines += 1;
        let _ = write!(out, "{{\"owner\":{},\"x\":", mine.owner);
        push_f64(out, mine.position.x);
        out.push_str(",\"y\":");
        push_f64(out, mine.position.y);
        out.push_str(",\"angle\":");
        push_f64(out, mine.angle_deg);
        out.push_str(",\"opacity\":");
        push_f64(out, mine.opacity);
        let _ = write!(
            out,
            ",\"settled\":{},\"armed\":{},\"countdown\":",
            mine.settled, mine.armed
        );
        push_opt_u32(out, mine.detonation_left);
        let _ = write!(
            out,
            ",\"blink_lit\":{},\"trigger_radius\":",
            tracker.mine_blink_lit(i)
        );
        push_f64(out, mine.trigger_radius);
        out.push('}');
    }

    // Equipment
    out.push_str("],\"equipment\":[");
    for (i, eq) in snap.equipment().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match *eq {
            EquipmentSnapshot::Shield {
                owner,
                center,
                radius,
                impacts_left,
                wave_phase,
                impacts,
            } => {
                let _ = write!(out, "{{\"kind\":\"shield\",\"owner\":{},\"x\":", owner);
                push_f64(out, center.x);
                out.push_str(",\"y\":");
                push_f64(out, center.y);
                out.push_str(",\"radius\":");
                push_f64(out, radius);
                let _ = write!(out, ",\"age\":{},\"impacts\":[", wave_phase);
                let mut cnt = 0usize;
                for imp in impacts.into_iter().flatten() {
                    if cnt > 0 {
                        out.push(',');
                    }
                    cnt += 1;
                    out.push('[');
                    push_f64(out, center.x + imp.offset.x);
                    out.push(',');
                    push_f64(out, center.y + imp.offset.y);
                    let _ = write!(out, ",{}]", imp.age);
                }
                let _ = write!(out, "],\"impacts_left\":{}}}", impacts_left);
            }
            EquipmentSnapshot::ElToro {
                owner,
                phase,
                horns,
                impacts_left,
                ..
            } => {
                let (phase_name, ticks) = match phase {
                    ToroPhase::Ready => ("ready", 0),
                    ToroPhase::Charging { ticks_left } => ("charge", ticks_left),
                    ToroPhase::Running { ticks_left } => ("running", ticks_left),
                };
                let _ = write!(
                    out,
                    "{{\"kind\":\"el_toro\",\"owner\":{},\"phase\":\"{}\",\"ticks\":{},\"impacts_left\":{},\"horns\":[[",
                    owner, phase_name, ticks, impacts_left
                );
                push_f64(out, horns[0].x);
                out.push(',');
                push_f64(out, horns[0].y);
                out.push_str("],[");
                push_f64(out, horns[1].x);
                out.push(',');
                push_f64(out, horns[1].y);
                out.push_str("]]}");
            }
        }
    }

    // El Toro trails
    out.push_str("],\"toro_trails\":[");
    for (i, trail) in snap.toro_trails().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let [s_l, e_l, e_r, s_r] = trail.corners;
        let cx = (s_l.x + e_l.x + e_r.x + s_r.x) * 0.25;
        let cy = (s_l.y + e_l.y + e_r.y + s_r.y) * 0.25;
        let dx = (e_l.x + e_r.x) * 0.5 - (s_l.x + s_r.x) * 0.5;
        let dy = (e_l.y + e_r.y) * 0.5 - (s_l.y + s_r.y) * 0.5;
        let angle = if dx == 0.0 && dy == 0.0 {
            0.0
        } else {
            dy.atan2(dx).to_degrees() + 90.0
        };
        let alpha = (1.0 - f64::from(trail.age) / 4.0).clamp(0.0, 1.0);
        let _ = write!(out, "{{\"owner\":{},\"x\":", trail.owner);
        push_f64(out, cx);
        out.push_str(",\"y\":");
        push_f64(out, cy);
        out.push_str(",\"angle\":");
        push_f64(out, angle);
        out.push_str(",\"alpha\":");
        push_f64(out, alpha);
        let _ = write!(out, ",\"age\":{},\"corners\":[", trail.age);
        for (j, c) in trail.corners.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push('[');
            push_f64(out, c.x);
            out.push(',');
            push_f64(out, c.y);
            out.push(']');
        }
        out.push_str("]}");
    }

    // Sounds
    out.push_str("],\"sounds\":[");
    for (i, &clip) in tracker.sounds.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_escaped_str(out, clip);
    }

    // Explosions
    out.push_str("],\"explosions\":[");
    for (i, exp) in tracker.explosions.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"x\":");
        push_f64(out, exp.x);
        out.push_str(",\"y\":");
        push_f64(out, exp.y);
        let _ = write!(out, ",\"owner\":{},\"kind\":\"{}\"}}", exp.owner, exp.kind);
    }

    // Authoritative simulation events (SimEvent)
    out.push_str("],\"events\":[");
    for (i, ev) in events.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match *ev {
            SimEvent::Kill {
                owner,
                victim,
                weapon,
            } => {
                let _ = write!(
                    out,
                    "{{\"kind\":\"kill\",\"owner\":{},\"victim\":{},\"weapon\":\"{}\"}}",
                    owner,
                    victim,
                    weapon.as_sdk_str()
                );
            }
            SimEvent::Detonated {
                owner,
                weapon,
                position,
            } => {
                let _ = write!(
                    out,
                    "{{\"kind\":\"detonated\",\"owner\":{},\"weapon\":\"{}\",\"x\":",
                    owner,
                    weapon.as_sdk_str()
                );
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
            SimEvent::WeaponFired {
                owner,
                weapon,
                position,
                angle_deg,
            } => {
                let _ = write!(
                    out,
                    "{{\"kind\":\"weapon_fired\",\"owner\":{},\"weapon\":\"{}\",\"x\":",
                    owner,
                    weapon_key(weapon)
                );
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push_str(",\"angle\":");
                push_f64(out, angle_deg);
                out.push('}');
            }
            SimEvent::BulletBounced { owner, position } => {
                let _ = write!(
                    out,
                    "{{\"kind\":\"bullet_bounced\",\"owner\":{},\"x\":",
                    owner
                );
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
            SimEvent::BulletExpired { owner, position } => {
                let _ = write!(
                    out,
                    "{{\"kind\":\"bullet_expired\",\"owner\":{},\"x\":",
                    owner
                );
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
            SimEvent::CrateSpawned { position } => {
                out.push_str("{\"kind\":\"crate_spawned\",\"x\":");
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
            SimEvent::CrateLanded { position } => {
                out.push_str("{\"kind\":\"crate_landed\",\"x\":");
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
            SimEvent::CratePicked { picker, position } => {
                let _ = write!(
                    out,
                    "{{\"kind\":\"crate_picked\",\"picker\":{},\"x\":",
                    picker
                );
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
            SimEvent::MineSettled { owner, position } => {
                let _ = write!(
                    out,
                    "{{\"kind\":\"mine_settled\",\"owner\":{},\"x\":",
                    owner
                );
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
            SimEvent::MineArmed { owner, position } => {
                let _ = write!(out, "{{\"kind\":\"mine_armed\",\"owner\":{},\"x\":", owner);
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
            SimEvent::ShieldHit { owner, position } => {
                let _ = write!(out, "{{\"kind\":\"shield_hit\",\"owner\":{},\"x\":", owner);
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
            SimEvent::ToroChargeStart { owner, position } => {
                let _ = write!(
                    out,
                    "{{\"kind\":\"toro_charge_start\",\"owner\":{},\"x\":",
                    owner
                );
                push_f64(out, position.x);
                out.push_str(",\"y\":");
                push_f64(out, position.y);
                out.push('}');
            }
        }
    }

    out.push_str("]}");
}

fn tank_angle(tanks: &[tank_core::TankSnapshot], owner: TankId) -> f64 {
    tanks
        .iter()
        .find(|t| t.id == owner)
        .map_or(0.0, |t| t.pose.angle_deg)
}
