//! 高效双轨对局存储：
//! 1. `.ttrep` 确定性输入回放（每 tick 每车仅 1 字节位掩码，16 车 60 秒约 24 KB）；
//! 2. `.telemetry.json` AI 复盘摘要（击杀/自杀/致死威胁/活跃度/超时与 stderr 报错，供 AI 自我改进代码）。

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use tank_core::{
    EquipmentSnapshot, Hit, MazeOptions, ProjectileKind, RenderSnapshot, TankId, TankInput,
    WeaponKind,
};

pub fn encode_input_byte(input: TankInput) -> u8 {
    u8::from(input.forward)
        | (u8::from(input.backward) << 1)
        | (u8::from(input.left) << 2)
        | (u8::from(input.right) << 3)
        | (u8::from(input.fire) << 4)
}

pub fn decode_input_byte(byte: u8) -> TankInput {
    TankInput {
        forward: (byte & 1) != 0,
        backward: (byte & 2) != 0,
        left: (byte & 4) != 0,
        right: (byte & 8) != 0,
        fire: (byte & 16) != 0,
    }
}

/// 紧凑确定性回放记录。
#[derive(Clone, Debug)]
pub struct ArenaReplay {
    pub seed: u64,
    pub tank_count: usize,
    pub maze: MazeOptions,
    pub bot_names: Vec<String>,
    pub frames: Vec<u8>,
}

impl ArenaReplay {
    pub fn new(seed: u64, tank_count: usize, maze: MazeOptions, bot_names: Vec<String>) -> Self {
        Self {
            seed,
            tank_count,
            maze,
            bot_names,
            frames: Vec::new(),
        }
    }

    pub fn push_tick(&mut self, inputs: &[TankInput]) {
        for &inp in inputs {
            self.frames.push(encode_input_byte(inp));
        }
    }

    pub fn tick_count(&self) -> usize {
        self.frames.len().checked_div(self.tank_count).unwrap_or(0)
    }

    pub fn tick_inputs(&self, tick: usize) -> Option<Vec<TankInput>> {
        let start = tick.checked_mul(self.tank_count)?;
        let end = start.checked_add(self.tank_count)?;
        let slice = self.frames.get(start..end)?;
        Some(slice.iter().copied().map(decode_input_byte).collect())
    }

    /// 保存为极简 `.ttrep` 文件（文本 Header + Hex 输入流）。
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        let mut out = String::with_capacity(256 + self.frames.len() * 2);
        let _ = writeln!(out, "TTREP_V1");
        let _ = writeln!(out, "seed={}", self.seed);
        let _ = writeln!(out, "tanks={}", self.tank_count);
        let _ = writeln!(
            out,
            "maze={}x{}:{}",
            self.maze.width,
            self.maze.height,
            u8::from(self.maze.open_dead_ends)
        );
        let _ = writeln!(out, "bots={}", self.bot_names.join(","));
        out.push_str("hex=");
        for &b in &self.frames {
            let _ = write!(out, "{b:02x}");
        }
        out.push('\n');
        fs::write(path, out).map_err(|e| format!("写入回放失败: {e}"))
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("读取回放失败: {e}"))?;
        let mut seed = 0u64;
        let mut tank_count = 2usize;
        let mut maze = MazeOptions::for_arena(2);
        let mut bot_names = Vec::new();
        let mut frames = Vec::new();
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("seed=") {
                seed = v.parse().map_err(|_| "无效 seed".to_string())?;
            } else if let Some(v) = line.strip_prefix("tanks=") {
                tank_count = v.parse().map_err(|_| "无效 tanks".to_string())?;
            } else if let Some(v) = line.strip_prefix("maze=") {
                let mut parts = v.split(':');
                let dims = parts.next().unwrap_or("10x8");
                let mut wh = dims.split('x');
                let w: u32 = wh.next().and_then(|x| x.parse().ok()).unwrap_or(10);
                let h: u32 = wh.next().and_then(|x| x.parse().ok()).unwrap_or(8);
                let open = parts.next() == Some("1");
                maze = MazeOptions {
                    width: w,
                    height: h,
                    open_dead_ends: open,
                };
            } else if let Some(v) = line.strip_prefix("bots=") {
                bot_names = v.split(',').map(str::to_string).collect();
            } else if let Some(hex) = line.strip_prefix("hex=") {
                let bytes = hex.as_bytes();
                frames.reserve(bytes.len() / 2);
                for pair in bytes.as_chunks::<2>().0 {
                    let s = std::str::from_utf8(pair).map_err(|_| "无效 hex".to_string())?;
                    let b = u8::from_str_radix(s, 16).map_err(|_| "无效 hex 字节".to_string())?;
                    frames.push(b);
                }
            }
        }
        Ok(Self {
            seed,
            tank_count,
            maze,
            bot_names,
            frames,
        })
    }
}

fn weapon_label(w: WeaponKind) -> &'static str {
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

fn projectile_label(k: ProjectileKind) -> &'static str {
    match k {
        ProjectileKind::FragBomb => "frag_bomb",
        ProjectileKind::Fragment => "fragment",
        ProjectileKind::Gatling => "gatling",
        ProjectileKind::Homing => "homing",
        ProjectileKind::RcMissile => "rc_missile",
    }
}

fn equipment_owner(eq: &EquipmentSnapshot) -> TankId {
    match *eq {
        EquipmentSnapshot::Shield { owner, .. } | EquipmentSnapshot::ElToro { owner, .. } => owner,
    }
}

fn nearest_threat(snapshot: &RenderSnapshot, vx: f64, vy: f64) -> (&'static str, Option<f64>) {
    let mut best_kind = "unknown";
    let mut best_d2 = f64::INFINITY;
    let mut consider = |kind: &'static str, x: f64, y: f64| {
        let dx = x - vx;
        let dy = y - vy;
        let d2 = dx * dx + dy * dy;
        if d2 < best_d2 {
            best_d2 = d2;
            best_kind = kind;
        }
    };
    for b in snapshot.bullets() {
        consider("bullet", b.position.x, b.position.y);
    }
    for p in snapshot.projectiles() {
        consider(projectile_label(p.kind), p.position.x, p.position.y);
    }
    for m in snapshot.mines() {
        consider("mine", m.position.x, m.position.y);
    }
    for l in snapshot.lasers() {
        for pt in &l.points {
            consider("laser", pt.x, pt.y);
        }
    }
    for d in snapshot.death_rays() {
        if d.warmup_left == 0 {
            for pt in &d.points {
                consider("death_ray", pt.x, pt.y);
            }
        }
    }
    if best_d2.is_finite() {
        (best_kind, Some(best_d2.sqrt()))
    } else {
        ("unknown", None)
    }
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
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
    out
}

#[derive(Clone, Debug)]
pub struct KillRecord {
    pub tick: u64,
    pub round: u64,
    pub killer: TankId,
    pub victim: TankId,
    pub suicide: bool,
    pub pre_death_bullets: usize,
    pub victim_pos: [f64; 2],
    pub victim_angle: f64,
    pub killer_weapon: &'static str,
    pub victim_weapon: &'static str,
    pub nearest_threat_kind: &'static str,
    pub nearest_threat_dist: Option<f64>,
}

/// 供 AI 自我改进的对局复盘遥测。
pub struct MatchTelemetry {
    pub bot_names: Vec<String>,
    pub kills: Vec<u64>,
    pub deaths: Vec<u64>,
    pub suicides: Vec<u64>,
    pub alive_ticks: Vec<u64>,
    pub shots_fired: Vec<u64>,
    pub crates_picked: Vec<u64>,
    pub idle_ticks: Vec<u64>,
    pub timeouts: Vec<u64>,
    pub exit_codes: Vec<Option<i32>>,
    pub stderr_tails: Vec<Vec<String>>,
    pub events: Vec<KillRecord>,
    recent_bullet_counts: VecDeque<usize>,
}

impl MatchTelemetry {
    pub fn new(bot_names: Vec<String>) -> Self {
        let n = bot_names.len();
        Self {
            bot_names,
            kills: vec![0; n],
            deaths: vec![0; n],
            suicides: vec![0; n],
            alive_ticks: vec![0; n],
            shots_fired: vec![0; n],
            crates_picked: vec![0; n],
            idle_ticks: vec![0; n],
            timeouts: vec![0; n],
            exit_codes: vec![None; n],
            stderr_tails: vec![Vec::new(); n],
            events: Vec::new(),
            recent_bullet_counts: VecDeque::with_capacity(64),
        }
    }

    pub fn set_bot_diagnostics(
        &mut self,
        slot: usize,
        timeouts: u64,
        exit_code: Option<i32>,
        stderr_tail: Vec<String>,
    ) {
        if slot < self.timeouts.len() {
            self.timeouts[slot] = timeouts;
            self.exit_codes[slot] = exit_code;
            self.stderr_tails[slot] = stderr_tail;
        }
    }

    pub fn observe(&mut self, snapshot: &RenderSnapshot, hits: &[Hit]) {
        self.observe_inner(None, None, snapshot, hits);
    }

    pub fn observe_with_inputs(
        &mut self,
        prev: &RenderSnapshot,
        inputs: &[TankInput],
        after: &RenderSnapshot,
        hits: &[Hit],
    ) {
        self.observe_inner(Some(prev), Some(inputs), after, hits);
    }

    fn observe_inner(
        &mut self,
        prev: Option<&RenderSnapshot>,
        _inputs: Option<&[TankInput]>,
        snapshot: &RenderSnapshot,
        hits: &[Hit],
    ) {
        for t in snapshot.tanks() {
            if t.alive {
                self.alive_ticks[t.id] += 1;
            }
        }
        if let Some(prev_snap) = prev {
            if !prev_snap.frozen()
                && !snapshot.frozen()
                && prev_snap.round_number() == snapshot.round_number()
            {
                for after_t in snapshot.tanks() {
                    let Some(prev_t) = prev_snap.tanks().get(after_t.id) else {
                        continue;
                    };
                    if !prev_t.alive || !after_t.alive {
                        continue;
                    }
                    let id = after_t.id;
                    if after_t.live_bullets > prev_t.live_bullets
                        || (prev_t.weapon != WeaponKind::Bullet
                            && after_t.weapon == WeaponKind::Bullet)
                    {
                        self.shots_fired[id] += 1;
                    }
                    let gained_weapon = prev_t.weapon == WeaponKind::Bullet
                        && after_t.weapon != WeaponKind::Bullet;
                    let had_eq = prev_snap
                        .equipment()
                        .iter()
                        .any(|e| equipment_owner(e) == id);
                    let has_eq = snapshot
                        .equipment()
                        .iter()
                        .any(|e| equipment_owner(e) == id);
                    if gained_weapon || (!had_eq && has_eq) {
                        self.crates_picked[id] += 1;
                    }
                    let dx = after_t.pose.position.x - prev_t.pose.position.x;
                    let dy = after_t.pose.position.y - prev_t.pose.position.y;
                    if dx * dx + dy * dy < 0.0025 {
                        self.idle_ticks[id] += 1;
                    }
                }
            }
        }
        let proj_count = snapshot.bullets().len() + snapshot.projectiles().len();
        if self.recent_bullet_counts.len() >= 50 {
            self.recent_bullet_counts.pop_front();
        }
        self.recent_bullet_counts.push_back(proj_count);
        let threat_snap = prev.unwrap_or(snapshot);
        for &h in hits {
            self.deaths[h.victim] += 1;
            let suicide = h.owner == h.victim;
            if suicide {
                self.suicides[h.owner] += 1;
            } else {
                self.kills[h.owner] += 1;
            }
            let victim_pose = threat_snap
                .tanks()
                .get(h.victim)
                .map_or(snapshot.tanks()[h.victim].pose, |t| t.pose);
            let killer_weapon = threat_snap
                .tanks()
                .get(h.owner)
                .map_or("unknown", |t| weapon_label(t.weapon));
            let victim_weapon = threat_snap
                .tanks()
                .get(h.victim)
                .map_or("unknown", |t| weapon_label(t.weapon));
            let (nearest_threat_kind, nearest_threat_dist) =
                nearest_threat(threat_snap, victim_pose.position.x, victim_pose.position.y);
            self.events.push(KillRecord {
                tick: snapshot.tick(),
                round: snapshot.round_number(),
                killer: h.owner,
                victim: h.victim,
                suicide,
                pre_death_bullets: proj_count,
                victim_pos: [victim_pose.position.x, victim_pose.position.y],
                victim_angle: victim_pose.angle_deg,
                killer_weapon,
                victim_weapon,
                nearest_threat_kind,
                nearest_threat_dist,
            });
        }
    }

    pub fn to_json(&self, scores: &[u64]) -> String {
        let mut s = String::with_capacity(4096);
        s.push_str("{\"bots\":[");
        for i in 0..self.bot_names.len() {
            if i > 0 {
                s.push(',');
            }
            let exit_str = self.exit_codes[i].map_or_else(|| "null".to_string(), |c| c.to_string());
            let _ = write!(
                s,
                "{{\"slot\":{},\"name\":\"{}\",\"score\":{},\"kills\":{},\"deaths\":{},\"suicides\":{},\"alive_ticks\":{},\"shots_fired\":{},\"crates_picked\":{},\"idle_ticks\":{},\"timeouts\":{},\"exit_code\":{},\"stderr_tail\":[",
                i,
                escape_json_str(&self.bot_names[i]),
                scores.get(i).copied().unwrap_or(0),
                self.kills[i],
                self.deaths[i],
                self.suicides[i],
                self.alive_ticks[i],
                self.shots_fired[i],
                self.crates_picked[i],
                self.idle_ticks[i],
                self.timeouts[i],
                exit_str
            );
            for (j, err_line) in self.stderr_tails[i].iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                let _ = write!(s, "\"{}\"", escape_json_str(err_line));
            }
            s.push_str("]}");
        }
        s.push_str("],\"events\":[");
        for (i, ev) in self.events.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let dist_str = ev
                .nearest_threat_dist
                .map_or_else(|| "null".to_string(), |d| format!("{d:.1}"));
            let _ = write!(
                s,
                "{{\"tick\":{},\"round\":{},\"killer\":{},\"victim\":{},\"suicide\":{},\"projectiles_on_field\":{},\"victim_pos\":[{:.1},{:.1}],\"victim_angle\":{:.1},\"killer_weapon\":\"{}\",\"victim_weapon\":\"{}\",\"nearest_threat_kind\":\"{}\",\"nearest_threat_dist\":{}}}",
                ev.tick,
                ev.round,
                ev.killer,
                ev.victim,
                ev.suicide,
                ev.pre_death_bullets,
                ev.victim_pos[0],
                ev.victim_pos[1],
                ev.victim_angle,
                ev.killer_weapon,
                ev.victim_weapon,
                ev.nearest_threat_kind,
                dist_str
            );
        }
        s.push_str("]}\n");
        s
    }

    pub fn save_json(&self, path: &Path, scores: &[u64]) -> Result<(), String> {
        fs::write(path, self.to_json(scores)).map_err(|e| format!("写入遥测失败: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escapes_stderr_and_bot_names_safely() {
        let mut tel = MatchTelemetry::new(vec!["Bot\"A\\1".to_string()]);
        tel.set_bot_diagnostics(
            0,
            7,
            Some(1),
            vec!["Traceback:\n  File \"a.py\"".to_string()],
        );
        let json = tel.to_json(&[3]);
        assert!(json.contains("\"name\":\"Bot\\\"A\\\\1\""));
        assert!(json.contains("\"timeouts\":7"));
        assert!(json.contains("\"exit_code\":1"));
        assert!(json.contains("Traceback:\\n  File \\\"a.py\\\""));
    }
}
