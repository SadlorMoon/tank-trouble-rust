//! 公平观测协议（JSON-Line）：严格只序列化人类肉眼可见的战场信息。

use std::fmt::Write;
use tank_core::{
    EquipmentSnapshot, ProjectileKind, RenderSnapshot, TankId, TankInput, WeaponKind,
};

fn weapon_str(w: WeaponKind) -> &'static str {
    match w {
        WeaponKind::Bullet => "bullet",
        WeaponKind::Laser => "laser",
        WeaponKind::Frag => "frag",
        WeaponKind::Gatling => "gatling",
        WeaponKind::Homing => "homing",
        WeaponKind::RcMissile => "rc_missile",
        WeaponKind::DeathRay => "death_ray",
        WeaponKind::Mine => "mine",
    }
}

fn projectile_str(k: ProjectileKind) -> &'static str {
    match k {
        ProjectileKind::FragBomb => "frag_bomb",
        ProjectileKind::Fragment => "fragment",
        ProjectileKind::Gatling => "gatling",
        ProjectileKind::Homing => "homing",
        ProjectileKind::RcMissile => "rc_missile",
    }
}

/// 回合开始时下发一次静态迷宫几何（不含任何 PRNG 种子或隐藏信息）。
pub fn encode_round_start(snapshot: &RenderSnapshot, slot: TankId) -> String {
    let (w, h) = snapshot.dimensions();
    let mut s = String::with_capacity(2048);
    let _ = write!(
        s,
        "{{\"type\":\"round_start\",\"slot\":{},\"tank_count\":{},\"round\":{},\"maze\":{{\"width\":{},\"height\":{},\"scale\":{:.4},\"wall_thickness\":{:.4},\"walls\":[",
        slot,
        snapshot.tanks().len(),
        snapshot.round_number(),
        w,
        h,
        snapshot.scale(),
        snapshot.wall_thickness()
    );
    for (i, wall) in snapshot.wall_segments().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let a = wall.start();
        let b = wall.end();
        let _ = write!(s, "[{:.2},{:.2},{:.2},{:.2}]", a.x, a.y, b.x, b.y);
    }
    s.push_str("]}}");
    s
}

/// 每 tick 仅序列化该视角可见的战场状态（通过 `snapshot.visible_for(slot)` 自动过滤隐身地雷）。
pub fn encode_tick_observation(snapshot: &RenderSnapshot, slot: TankId) -> String {
    let vis = snapshot;
    let mut s = String::with_capacity(2048);
    let _ = write!(
        s,
        "{{\"type\":\"tick\",\"tick\":{},\"round\":{},\"self_id\":{},\"frozen\":{},\"tanks\":[",
        vis.tick(),
        vis.round_number(),
        slot,
        vis.frozen()
    );
    for (i, t) in vis.tanks().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"id\":{},\"team\":{},\"x\":{:.2},\"y\":{:.2},\"angle\":{:.2},\"alive\":{},\"weapon\":\"{}\",\"live_bullets\":{},\"locked\":{},\"score\":{}}}",
            t.id,
            t.team.map_or_else(|| "null".to_string(), |tm| tm.to_string()),
            t.pose.position.x,
            t.pose.position.y,
            t.pose.angle_deg,
            t.alive,
            weapon_str(t.weapon),
            t.live_bullets,
            t.control_locked,
            t.score
        );
    }
    s.push_str("],\"bullets\":[");
    for (i, b) in vis.bullets().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"owner\":{},\"x\":{:.2},\"y\":{:.2},\"vx\":{:.2},\"vy\":{:.2}}}",
            b.owner, b.position.x, b.position.y, b.velocity.x, b.velocity.y
        );
    }
    s.push_str("],\"projectiles\":[");
    for (i, p) in vis.projectiles().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"kind\":\"{}\",\"owner\":{},\"x\":{:.2},\"y\":{:.2},\"vx\":{:.2},\"vy\":{:.2},\"angle\":{:.1}}}",
            projectile_str(p.kind),
            p.owner,
            p.position.x,
            p.position.y,
            p.velocity.x,
            p.velocity.y,
            p.angle_deg
        );
    }
    s.push_str("],\"crates\":[");
    for (i, c) in vis.crates().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let wname = vis.crate_weapon(i).map_or("unknown", weapon_str);
        let _ = write!(
            s,
            "{{\"x\":{:.2},\"y\":{:.2},\"landed\":{},\"weapon\":\"{}\"}}",
            c.position.x, c.position.y, c.landed, wname
        );
    }
    s.push_str("],\"mines\":[");
    let mut first_mine = true;
    for m in vis.mines() {
        // 严格过滤隐身地雷（opacity == 0 且非自己埋设的已隐藏地雷不可见）
        if m.opacity <= 0.0 && m.owner != slot {
            continue;
        }
        if !first_mine {
            s.push(',');
        }
        first_mine = false;
        let _ = write!(
            s,
            "{{\"owner\":{},\"x\":{:.2},\"y\":{:.2},\"armed\":{}}}",
            m.owner, m.position.x, m.position.y, m.armed
        );
    }
    s.push_str("],\"equipment\":[");
    for (i, eq) in vis.equipment().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        match *eq {
            EquipmentSnapshot::Shield {
                owner,
                radius,
                impacts_left,
                ..
            } => {
                let _ = write!(
                    s,
                    "{{\"owner\":{},\"kind\":\"shield\",\"radius\":{:.2},\"impacts_left\":{}}}",
                    owner, radius, impacts_left
                );
            }
            EquipmentSnapshot::ElToro {
                owner,
                impacts_left,
                ..
            } => {
                let _ = write!(
                    s,
                    "{{\"owner\":{},\"kind\":\"el_toro\",\"impacts_left\":{}}}",
                    owner, impacts_left
                );
            }
        }
    }
    s.push_str("],\"aimers\":[");
    for (i, a) in vis.aimers().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{{\"owner\":{},\"points\":[", a.owner);
        for (j, pt) in a.points.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            let _ = write!(s, "[{:.1},{:.1}]", pt.x, pt.y);
        }
        s.push_str("]}");
    }
    s.push_str("],\"lasers\":[");
    for (i, l) in vis.lasers().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{{\"owner\":{},\"points\":[", l.owner);
        for (j, pt) in l.points.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            let _ = write!(s, "[{:.1},{:.1}]", pt.x, pt.y);
        }
        s.push_str("]}");
    }
    s.push_str("],\"death_rays\":[");
    for (i, d) in vis.death_rays().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"owner\":{},\"warmup_left\":{},\"active\":{},\"points\":[",
            d.owner,
            d.warmup_left,
            d.warmup_left == 0
        );
        for (j, pt) in d.points.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            let _ = write!(s, "[{:.1},{:.1}]", pt.x, pt.y);
        }
        s.push_str("]}");
    }
    s.push_str("]}");
    s
}

/// 解析外部 Bot 输出的 JSON 动作行（仅接受与人类键盘等价的 5 个布尔按键）。
pub fn parse_action_line(line: &str) -> TankInput {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    let check = |long: &str, short: &str| -> bool {
        for key in [long, short] {
            if compact.contains(&format!("\"{key}\":true"))
                || compact.contains(&format!("\"{key}\":1"))
            {
                return true;
            }
        }
        false
    };
    TankInput {
        forward: check("forward", "f"),
        backward: check("backward", "b"),
        left: check("left", "l"),
        right: check("right", "r"),
        fire: check("fire", "s"),
    }
}

/// 解析动作行并提取可选的 `"tick": N` 字段，防止迟到回复串到下一帧。
pub fn parse_action_with_tick(line: &str) -> (Option<u64>, TankInput) {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    let tick = compact.find("\"tick\":").and_then(|pos| {
        let rest = &compact[pos + 7..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse::<u64>().ok()
    });
    (tick, parse_action_line(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_compact_action_json() {
        let a = parse_action_line(r#"{"forward": true, "left": true, "fire": false}"#);
        assert_eq!(
            a,
            TankInput {
                forward: true,
                backward: false,
                left: true,
                right: false,
                fire: false,
            }
        );
        let b = parse_action_line(r#"{"b":1,"r":1,"s":1}"#);
        assert_eq!(
            b,
            TankInput {
                forward: false,
                backward: true,
                left: false,
                right: true,
                fire: true,
            }
        );
    }
}
