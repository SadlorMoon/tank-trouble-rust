//! 高效双轨对局存储：
//! 1. `.ttrep` 确定性输入回放（每 tick 每车仅 1 字节位掩码，16 车 60 秒约 24 KB）；
//! 2. `.telemetry.json` AI 复盘摘要（击杀/自杀/致死威胁/活跃度/超时与 stderr 报错，供 AI 自我改进代码）。

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use tank_core::{
    BattleOptions, EquipmentSnapshot, Hit, MazeOptions, MazeSymmetry, Point, ProjectileKind,
    RenderSnapshot, TankId, TankInput, TeamPing, TeamPingKind, WeaponKind,
};

const PRE_DEATH_BUFFER_LEN: usize = 51;
const PRE_DEATH_OFFSETS: [u64; 4] = [50, 30, 15, 1];
const RECENT_THOUGHTS_LIMIT: usize = 32;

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

/// 回放中记录的稀疏团队语义信号事件。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplayPingEvent {
    pub frame_index: usize,
    pub ping: TeamPing,
}

fn ping_kind_tag(kind: TeamPingKind) -> (&'static str, Option<TankId>) {
    match kind {
        TeamPingKind::Focus { target } => ("focus", Some(target)),
        TeamPingKind::HoldLine => ("hold_line", None),
        TeamPingKind::TakeCrate => ("take_crate", None),
        TeamPingKind::MineWarning => ("mine_warning", None),
        TeamPingKind::Retreat => ("retreat", None),
    }
}

fn parse_ping_kind(tag: &str, target: Option<TankId>) -> Option<TeamPingKind> {
    match tag {
        "focus" => Some(TeamPingKind::Focus { target: target? }),
        "hold_line" => Some(TeamPingKind::HoldLine),
        "take_crate" => Some(TeamPingKind::TakeCrate),
        "mine_warning" => Some(TeamPingKind::MineWarning),
        "retreat" => Some(TeamPingKind::Retreat),
        _ => None,
    }
}

fn symmetry_tag(sym: MazeSymmetry) -> &'static str {
    match sym {
        MazeSymmetry::None => "none",
        MazeSymmetry::MirrorX => "mirrorx",
        MazeSymmetry::Point180 => "point180",
    }
}

fn parse_symmetry_tag(raw: &str) -> MazeSymmetry {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mirrorx" | "mirror_x" => MazeSymmetry::MirrorX,
        "point180" | "point_180" => MazeSymmetry::Point180,
        _ => MazeSymmetry::None,
    }
}

/// 紧凑确定性回放记录。
#[derive(Clone, Debug)]
pub struct ArenaReplay {
    pub seed: u64,
    pub tank_count: usize,
    pub maze: MazeOptions,
    pub bot_names: Vec<String>,
    pub teams: Vec<Option<u8>>,
    pub lives_per_tank: u8,
    pub symmetry: MazeSymmetry,
    pub airdrop_enabled: bool,
    pub storm_start_tick: Option<u32>,
    pub mine_limit_per_tank: Option<u8>,
    pub mine_ttl_ticks: Option<u32>,
    pub pings: Vec<ReplayPingEvent>,
    pub frames: Vec<u8>,
}

impl ArenaReplay {
    pub fn new(seed: u64, tank_count: usize, maze: MazeOptions, bot_names: Vec<String>) -> Self {
        Self {
            seed,
            tank_count,
            maze,
            bot_names,
            teams: vec![None; tank_count],
            lives_per_tank: 1,
            symmetry: MazeSymmetry::None,
            airdrop_enabled: false,
            storm_start_tick: None,
            mine_limit_per_tank: None,
            mine_ttl_ticks: None,
            pings: Vec::new(),
            frames: Vec::new(),
        }
    }

    pub fn with_teams(mut self, teams: &[Option<u8>]) -> Self {
        self.teams = (0..self.tank_count)
            .map(|i| teams.get(i).copied().flatten())
            .collect();
        self
    }

    pub fn with_battle_options(mut self, opts: &BattleOptions) -> Self {
        self.lives_per_tank = opts.lives_per_tank.clamp(1, 5);
        self.symmetry = opts.symmetry;
        self.airdrop_enabled = opts.airdrop_enabled;
        self.storm_start_tick = opts.storm_start_tick;
        self.mine_limit_per_tank = opts.mine_limit_per_tank;
        self.mine_ttl_ticks = opts.mine_ttl_ticks;
        self
    }

    pub fn push_ping(&mut self, frame_index: usize, ping: TeamPing) {
        self.pings.push(ReplayPingEvent { frame_index, ping });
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
        if self.teams.iter().any(Option::is_some) {
            out.push_str("teams=");
            for (idx, team) in self.teams.iter().take(self.tank_count).enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{}", team.unwrap_or(0));
            }
            out.push('\n');
        }
        if self.lives_per_tank != 1 {
            let _ = writeln!(out, "lives={}", self.lives_per_tank);
        }
        if self.symmetry != MazeSymmetry::None {
            let _ = writeln!(out, "symmetry={}", symmetry_tag(self.symmetry));
        }
        if self.airdrop_enabled {
            let _ = writeln!(out, "airdrop=1");
        }
        if let Some(storm) = self.storm_start_tick {
            let _ = writeln!(out, "storm={storm}");
        }
        if let Some(limit) = self.mine_limit_per_tank {
            let _ = writeln!(out, "mine_limit={limit}");
        }
        if let Some(ttl) = self.mine_ttl_ticks {
            let _ = writeln!(out, "mine_ttl={ttl}");
        }
        if !self.pings.is_empty() {
            out.push_str("pings=");
            for (idx, ev) in self.pings.iter().enumerate() {
                if idx > 0 {
                    out.push(';');
                }
                let (tag, target) = ping_kind_tag(ev.ping.kind);
                let target_s = target.map_or(-1_isize, |t| t as isize);
                let _ = write!(
                    out,
                    "{}:{}:{}:{}:{}:{:.2}:{:.2}:{}",
                    ev.frame_index,
                    ev.ping.sender,
                    ev.ping.team,
                    tag,
                    target_s,
                    ev.ping.position.x,
                    ev.ping.position.y,
                    ev.ping.tick
                );
            }
            out.push('\n');
        }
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
        let mut teams: Vec<Option<u8>> = Vec::new();
        let mut lives_per_tank = 1u8;
        let mut symmetry = MazeSymmetry::None;
        let mut airdrop_enabled = false;
        let mut storm_start_tick: Option<u32> = None;
        let mut mine_limit_per_tank: Option<u8> = None;
        let mut mine_ttl_ticks: Option<u32> = None;
        let mut pings: Vec<ReplayPingEvent> = Vec::new();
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
            } else if let Some(v) = line.strip_prefix("teams=") {
                teams = v
                    .split(',')
                    .map(|part| match part.trim().parse::<u8>() {
                        Ok(t) if (1..=4).contains(&t) => Some(t),
                        _ => None,
                    })
                    .collect();
            } else if let Some(v) = line.strip_prefix("lives=") {
                if let Ok(n) = v.trim().parse::<u8>() {
                    lives_per_tank = n.clamp(1, 5);
                }
            } else if let Some(v) = line.strip_prefix("symmetry=") {
                symmetry = parse_symmetry_tag(v);
            } else if let Some(v) = line.strip_prefix("airdrop=") {
                let trimmed = v.trim();
                airdrop_enabled = trimmed == "1" || trimmed.eq_ignore_ascii_case("true");
            } else if let Some(v) = line.strip_prefix("storm=") {
                storm_start_tick = v.trim().parse::<u32>().ok();
            } else if let Some(v) = line.strip_prefix("mine_limit=") {
                mine_limit_per_tank = v.trim().parse::<u8>().ok();
            } else if let Some(v) = line.strip_prefix("mine_ttl=") {
                mine_ttl_ticks = v.trim().parse::<u32>().ok();
            } else if let Some(v) = line.strip_prefix("pings=") {
                for item in v.split(';').filter(|s| !s.is_empty()) {
                    let parts: Vec<&str> = item.split(':').collect();
                    if parts.len() < 8 {
                        continue;
                    }
                    let Ok(frame_index) = parts[0].parse::<usize>() else {
                        continue;
                    };
                    let Ok(sender) = parts[1].parse::<TankId>() else {
                        continue;
                    };
                    let Ok(team) = parts[2].parse::<u8>() else {
                        continue;
                    };
                    let target = parts[4]
                        .parse::<isize>()
                        .ok()
                        .and_then(|v| (v >= 0).then_some(v as TankId));
                    let Some(kind) = parse_ping_kind(parts[3], target) else {
                        continue;
                    };
                    let (Ok(x), Ok(y)) = (parts[5].parse::<f64>(), parts[6].parse::<f64>()) else {
                        continue;
                    };
                    let Ok(tick) = parts[7].parse::<u64>() else {
                        continue;
                    };
                    pings.push(ReplayPingEvent {
                        frame_index,
                        ping: TeamPing {
                            sender,
                            team,
                            tick,
                            kind,
                            position: Point::new(x, y),
                        },
                    });
                }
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
        teams.resize(tank_count, None);
        Ok(Self {
            seed,
            tank_count,
            maze,
            bot_names,
            teams,
            lives_per_tank,
            symmetry,
            airdrop_enabled,
            storm_start_tick,
            mine_limit_per_tank,
            mine_ttl_ticks,
            pings,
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
        EquipmentSnapshot::Shield { owner, .. }
        | EquipmentSnapshot::ElToro { owner, .. }
        | EquipmentSnapshot::ElectroShield { owner, .. } => owner,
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
struct CompactTankFrame {
    id: TankId,
    team: Option<u8>,
    x: f64,
    y: f64,
    angle: f64,
    alive: bool,
    weapon: &'static str,
    lives: u8,
    invuln_ticks: u16,
}

#[derive(Clone, Debug)]
struct CompactProjFrame {
    kind: &'static str,
    owner: TankId,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
}

#[derive(Clone, Debug)]
struct CompactFrameSummary {
    round: u64,
    tick: u64,
    tanks: Vec<CompactTankFrame>,
    projectiles: Vec<CompactProjFrame>,
}

impl CompactFrameSummary {
    fn from_snapshot(snapshot: &RenderSnapshot) -> Self {
        let tanks = snapshot
            .tanks()
            .iter()
            .map(|t| CompactTankFrame {
                id: t.id,
                team: t.team,
                x: t.pose.position.x,
                y: t.pose.position.y,
                angle: t.pose.angle_deg,
                alive: t.alive,
                weapon: weapon_label(t.weapon),
                lives: t.lives,
                invuln_ticks: t.invuln_ticks,
            })
            .collect();
        let mut projectiles =
            Vec::with_capacity(snapshot.bullets().len() + snapshot.projectiles().len());
        for b in snapshot.bullets() {
            projectiles.push(CompactProjFrame {
                kind: "bullet",
                owner: b.owner,
                x: b.position.x,
                y: b.position.y,
                vx: b.velocity.x,
                vy: b.velocity.y,
            });
        }
        for p in snapshot.projectiles() {
            projectiles.push(CompactProjFrame {
                kind: projectile_label(p.kind),
                owner: p.owner,
                x: p.position.x,
                y: p.position.y,
                vx: p.velocity.x,
                vy: p.velocity.y,
            });
        }
        Self {
            round: snapshot.round_number(),
            tick: snapshot.tick(),
            tanks,
            projectiles,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PreDeathEnemy {
    pub id: TankId,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub weapon: &'static str,
    pub lives: u8,
    pub dist: f64,
}

#[derive(Clone, Debug)]
pub struct PreDeathProjectile {
    pub kind: &'static str,
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub dist: f64,
}

#[derive(Clone, Debug)]
pub struct PreDeathKeyframe {
    pub dt: i64,
    pub tick: u64,
    pub self_pos: [f64; 2],
    pub self_angle: f64,
    pub self_weapon: &'static str,
    pub self_lives: u8,
    pub self_invuln_ticks: u16,
    pub nearest_enemies: Vec<PreDeathEnemy>,
    pub nearest_projectiles: Vec<PreDeathProjectile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotThoughtRecord {
    pub round: u64,
    pub tick: u64,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct KillRecord {
    pub tick: u64,
    pub round: u64,
    pub killer: TankId,
    pub victim: TankId,
    pub suicide: bool,
    pub friendly_fire: bool,
    pub pre_death_bullets: usize,
    pub victim_pos: [f64; 2],
    pub victim_angle: f64,
    pub killer_weapon: &'static str,
    pub victim_weapon: &'static str,
    pub nearest_threat_kind: &'static str,
    pub nearest_threat_dist: Option<f64>,
    pub pre_death_2s: Vec<PreDeathKeyframe>,
}

/// 供 AI 自我改进的对局复盘遥测。
pub struct MatchTelemetry {
    pub bot_names: Vec<String>,
    pub teams: Vec<Option<u8>>,
    pub kills: Vec<u64>,
    pub friendly_kills: Vec<u64>,
    pub deaths: Vec<u64>,
    pub suicides: Vec<u64>,
    pub pings_sent: Vec<u64>,
    pub alive_ticks: Vec<u64>,
    pub shots_fired: Vec<u64>,
    pub crates_picked: Vec<u64>,
    pub idle_ticks: Vec<u64>,
    pub timeouts: Vec<u64>,
    pub latency_ms: Vec<Option<(f64, f64, f64)>>,
    pub exit_codes: Vec<Option<i32>>,
    pub stderr_tails: Vec<Vec<String>>,
    pub recent_thoughts: Vec<VecDeque<BotThoughtRecord>>,
    pub events: Vec<KillRecord>,
    recent_bullet_counts: VecDeque<usize>,
    recent_frames: VecDeque<CompactFrameSummary>,
}

impl MatchTelemetry {
    pub fn new(bot_names: Vec<String>) -> Self {
        let n = bot_names.len();
        Self {
            bot_names,
            teams: vec![None; n],
            kills: vec![0; n],
            friendly_kills: vec![0; n],
            deaths: vec![0; n],
            suicides: vec![0; n],
            pings_sent: vec![0; n],
            alive_ticks: vec![0; n],
            shots_fired: vec![0; n],
            crates_picked: vec![0; n],
            idle_ticks: vec![0; n],
            timeouts: vec![0; n],
            latency_ms: vec![None; n],
            exit_codes: vec![None; n],
            stderr_tails: vec![Vec::new(); n],
            recent_thoughts: vec![VecDeque::new(); n],
            events: Vec::new(),
            recent_bullet_counts: VecDeque::with_capacity(64),
            recent_frames: VecDeque::with_capacity(PRE_DEATH_BUFFER_LEN + 1),
        }
    }

    pub fn set_teams(&mut self, teams: &[Option<u8>]) {
        for (slot, dst) in self.teams.iter_mut().enumerate() {
            *dst = teams.get(slot).copied().flatten();
        }
    }

    pub fn record_ping(&mut self, sender: TankId) {
        if let Some(count) = self.pings_sent.get_mut(sender) {
            *count += 1;
        }
    }

    pub fn record_thought(
        &mut self,
        slot: TankId,
        round: u64,
        tick: u64,
        thought: impl Into<String>,
    ) {
        let Some(buf) = self.recent_thoughts.get_mut(slot) else {
            return;
        };
        let Some(cleaned) = crate::protocol::sanitize_thought(&thought.into()) else {
            return;
        };
        if buf
            .back()
            .is_some_and(|prev| prev.round == round && prev.text == cleaned)
        {
            return;
        }
        if buf.len() >= RECENT_THOUGHTS_LIMIT {
            buf.pop_front();
        }
        buf.push_back(BotThoughtRecord {
            round,
            tick,
            text: cleaned,
        });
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

    pub fn set_bot_latency(&mut self, slot: usize, latency_ms: Option<(f64, f64, f64)>) {
        if let Some(dst) = self.latency_ms.get_mut(slot) {
            *dst = latency_ms;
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
        self.push_frame_summary(threat_snap);
        for &h in hits {
            self.deaths[h.victim] += 1;
            let suicide = h.owner == h.victim;
            let killer_team = threat_snap
                .tanks()
                .get(h.owner)
                .and_then(|t| t.team)
                .or_else(|| self.teams.get(h.owner).copied().flatten());
            let victim_team = threat_snap
                .tanks()
                .get(h.victim)
                .and_then(|t| t.team)
                .or_else(|| self.teams.get(h.victim).copied().flatten());
            let friendly_fire = !suicide
                && killer_team.is_some()
                && killer_team == victim_team;
            if suicide {
                self.suicides[h.owner] += 1;
            } else if friendly_fire {
                self.friendly_kills[h.owner] += 1;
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
            let pre_death_2s = self.extract_pre_death_2s(
                h.victim,
                victim_team,
                snapshot.round_number(),
                snapshot.tick(),
            );
            self.events.push(KillRecord {
                tick: snapshot.tick(),
                round: snapshot.round_number(),
                killer: h.owner,
                victim: h.victim,
                suicide,
                friendly_fire,
                pre_death_bullets: proj_count,
                victim_pos: [victim_pose.position.x, victim_pose.position.y],
                victim_angle: victim_pose.angle_deg,
                killer_weapon,
                victim_weapon,
                nearest_threat_kind,
                nearest_threat_dist,
                pre_death_2s,
            });
        }
    }

    fn push_frame_summary(&mut self, snapshot: &RenderSnapshot) {
        let round = snapshot.round_number();
        let tick = snapshot.tick();
        if let Some(last) = self.recent_frames.back() {
            if last.round != round {
                self.recent_frames.clear();
            } else if last.tick == tick {
                return;
            }
        }
        if self.recent_frames.len() >= PRE_DEATH_BUFFER_LEN {
            self.recent_frames.pop_front();
        }
        self.recent_frames
            .push_back(CompactFrameSummary::from_snapshot(snapshot));
    }

    fn extract_pre_death_2s(
        &self,
        victim: TankId,
        victim_team: Option<u8>,
        death_round: u64,
        death_tick: u64,
    ) -> Vec<PreDeathKeyframe> {
        let mut chosen_ticks = Vec::with_capacity(PRE_DEATH_OFFSETS.len());
        let mut out = Vec::with_capacity(PRE_DEATH_OFFSETS.len());
        for offset in PRE_DEATH_OFFSETS {
            if death_tick < offset {
                continue;
            }
            let target_tick = death_tick - offset;
            let best = self
                .recent_frames
                .iter()
                .filter(|f| f.round == death_round && f.tick <= death_tick)
                .min_by_key(|f| f.tick.abs_diff(target_tick));
            if let Some(frame) = best {
                if chosen_ticks.contains(&frame.tick) {
                    continue;
                }
                chosen_ticks.push(frame.tick);
                if let Some(kf) =
                    build_pre_death_keyframe(frame, victim, victim_team, death_tick)
                {
                    out.push(kf);
                }
            }
        }
        if out.is_empty() {
            if let Some(frame) = self
                .recent_frames
                .iter()
                .rev()
                .find(|f| f.round == death_round)
            {
                if let Some(kf) =
                    build_pre_death_keyframe(frame, victim, victim_team, death_tick)
                {
                    out.push(kf);
                }
            }
        }
        out
    }

    pub fn to_json(&self, scores: &[u64]) -> String {
        let mut s = String::with_capacity(4096);
        s.push_str("{\"bots\":[");
        for i in 0..self.bot_names.len() {
            if i > 0 {
                s.push(',');
            }
            let exit_str = self.exit_codes[i].map_or_else(|| "null".to_string(), |c| c.to_string());
            let team_str = self.teams[i].map_or_else(|| "null".to_string(), |t| t.to_string());
            let lat_str = self.latency_ms[i].map_or_else(
                || "null".to_string(),
                |(avg, p95, max)| format!("{{\"avg\":{avg:.2},\"p95\":{p95:.2},\"max\":{max:.2}}}"),
            );
            let _ = write!(
                s,
                "{{\"slot\":{},\"name\":\"{}\",\"team\":{},\"score\":{},\"kills\":{},\"friendly_kills\":{},\"deaths\":{},\"suicides\":{},\"pings_sent\":{},\"alive_ticks\":{},\"shots_fired\":{},\"crates_picked\":{},\"idle_ticks\":{},\"timeouts\":{},\"latency_ms\":{},\"exit_code\":{},\"stderr_tail\":[",
                i,
                escape_json_str(&self.bot_names[i]),
                team_str,
                scores.get(i).copied().unwrap_or(0),
                self.kills[i],
                self.friendly_kills[i],
                self.deaths[i],
                self.suicides[i],
                self.pings_sent[i],
                self.alive_ticks[i],
                self.shots_fired[i],
                self.crates_picked[i],
                self.idle_ticks[i],
                self.timeouts[i],
                lat_str,
                exit_str
            );
            for (j, err_line) in self.stderr_tails[i].iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                let _ = write!(s, "\"{}\"", escape_json_str(err_line));
            }
            s.push_str("],\"thoughts\":[");
            for (j, th) in self.recent_thoughts[i].iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                let _ = write!(
                    s,
                    "{{\"round\":{},\"tick\":{},\"text\":\"{}\"}}",
                    th.round,
                    th.tick,
                    escape_json_str(&th.text)
                );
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
                "{{\"tick\":{},\"round\":{},\"killer\":{},\"victim\":{},\"suicide\":{},\"friendly_fire\":{},\"projectiles_on_field\":{},\"victim_pos\":[{:.1},{:.1}],\"victim_angle\":{:.1},\"killer_weapon\":\"{}\",\"victim_weapon\":\"{}\",\"nearest_threat_kind\":\"{}\",\"nearest_threat_dist\":{},\"pre_death_2s\":[",
                ev.tick,
                ev.round,
                ev.killer,
                ev.victim,
                ev.suicide,
                ev.friendly_fire,
                ev.pre_death_bullets,
                ev.victim_pos[0],
                ev.victim_pos[1],
                ev.victim_angle,
                ev.killer_weapon,
                ev.victim_weapon,
                ev.nearest_threat_kind,
                dist_str
            );
            for (k, kf) in ev.pre_death_2s.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                let _ = write!(
                    s,
                    "{{\"dt\":{},\"tick\":{},\"self\":{{\"x\":{:.1},\"y\":{:.1},\"angle\":{:.1},\"weapon\":\"{}\",\"lives\":{},\"invuln_ticks\":{}}},\"enemies\":[",
                    kf.dt,
                    kf.tick,
                    kf.self_pos[0],
                    kf.self_pos[1],
                    kf.self_angle,
                    kf.self_weapon,
                    kf.self_lives,
                    kf.self_invuln_ticks
                );
                for (ei, e) in kf.nearest_enemies.iter().enumerate() {
                    if ei > 0 {
                        s.push(',');
                    }
                    let _ = write!(
                        s,
                        "{{\"id\":{},\"x\":{:.1},\"y\":{:.1},\"angle\":{:.1},\"weapon\":\"{}\",\"lives\":{},\"dist\":{:.1}}}",
                        e.id, e.x, e.y, e.angle, e.weapon, e.lives, e.dist
                    );
                }
                s.push_str("],\"projectiles\":[");
                for (pi, p) in kf.nearest_projectiles.iter().enumerate() {
                    if pi > 0 {
                        s.push(',');
                    }
                    let _ = write!(
                        s,
                        "{{\"kind\":\"{}\",\"owner\":{},\"x\":{:.1},\"y\":{:.1},\"vx\":{:.1},\"vy\":{:.1},\"dist\":{:.1}}}",
                        p.kind, p.owner, p.x, p.y, p.vx, p.vy, p.dist
                    );
                }
                s.push_str("]}");
            }
            s.push_str("]}");
        }
        s.push_str("]}\n");
        s
    }

    pub fn save_json(&self, path: &Path, scores: &[u64]) -> Result<(), String> {
        fs::write(path, self.to_json(scores)).map_err(|e| format!("写入遥测失败: {e}"))
    }
}

fn build_pre_death_keyframe(
    frame: &CompactFrameSummary,
    victim: TankId,
    victim_team: Option<u8>,
    death_tick: u64,
) -> Option<PreDeathKeyframe> {
    let self_tank = frame.tanks.iter().find(|t| t.id == victim)?;
    let sx = self_tank.x;
    let sy = self_tank.y;
    let mut enemies: Vec<PreDeathEnemy> = frame
        .tanks
        .iter()
        .filter(|t| {
            t.alive
                && t.id != victim
                && !(victim_team.is_some() && t.team == victim_team)
        })
        .map(|t| {
            let dist = tank_core::det_math::hypot(t.x - sx, t.y - sy);
            PreDeathEnemy {
                id: t.id,
                x: t.x,
                y: t.y,
                angle: t.angle,
                weapon: t.weapon,
                lives: t.lives,
                dist,
            }
        })
        .collect();
    enemies.sort_by(|a, b| a.dist.total_cmp(&b.dist));
    enemies.truncate(2);

    let mut projectiles: Vec<PreDeathProjectile> = frame
        .projectiles
        .iter()
        .map(|p| {
            let dist = tank_core::det_math::hypot(p.x - sx, p.y - sy);
            PreDeathProjectile {
                kind: p.kind,
                owner: p.owner,
                x: p.x,
                y: p.y,
                vx: p.vx,
                vy: p.vy,
                dist,
            }
        })
        .collect();
    projectiles.sort_by(|a, b| a.dist.total_cmp(&b.dist));
    projectiles.truncate(3);

    Some(PreDeathKeyframe {
        dt: frame.tick as i64 - death_tick as i64,
        tick: frame.tick,
        self_pos: [sx, sy],
        self_angle: self_tank.angle,
        self_weapon: self_tank.weapon,
        self_lives: self_tank.lives,
        self_invuln_ticks: self_tank.invuln_ticks,
        nearest_enemies: enemies,
        nearest_projectiles: projectiles,
    })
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

    #[test]
    fn replay_round_trips_teams_and_pings_and_remains_backwards_compatible() {
        let tmp = std::env::temp_dir().join("tank_arena_replay_teams_pings_test.ttrep");
        let maze = MazeOptions::for_arena(4);
        let mut rep = ArenaReplay::new(
            2026,
            4,
            maze,
            vec!["A".into(), "B".into(), "C".into(), "D".into()],
        )
        .with_teams(&[Some(1), Some(1), Some(2), Some(2)]);
        rep.push_tick(&[TankInput::default(); 4]);
        rep.push_ping(
            0,
            TeamPing {
                sender: 0,
                team: 1,
                tick: 12,
                kind: TeamPingKind::Focus { target: 2 },
                position: Point::new(123.5, 45.25),
            },
        );
        rep.push_ping(
            0,
            TeamPing {
                sender: 1,
                team: 1,
                tick: 14,
                kind: TeamPingKind::MineWarning,
                position: Point::new(88.0, 99.5),
            },
        );
        rep.save_to_file(&tmp).unwrap();
        let loaded = ArenaReplay::load_from_file(&tmp).unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(loaded.teams, vec![Some(1), Some(1), Some(2), Some(2)]);
        assert_eq!(loaded.pings.len(), 2);
        assert_eq!(loaded.pings[0].ping.kind, TeamPingKind::Focus { target: 2 });
        assert_eq!(loaded.pings[1].ping.kind, TeamPingKind::MineWarning);
        assert_eq!(loaded.tick_count(), 1);
        // Default battle options stay at defaults and remain omitted from header
        assert_eq!(loaded.lives_per_tank, 1);
        assert_eq!(loaded.symmetry, MazeSymmetry::None);
        assert!(!loaded.airdrop_enabled);
        assert_eq!(loaded.storm_start_tick, None);
        assert_eq!(loaded.mine_limit_per_tank, None);
        assert_eq!(loaded.mine_ttl_ticks, None);
    }

    #[test]
    fn replay_round_trips_wave_a1_metadata_tags_and_omits_defaults() {
        let tmp = std::env::temp_dir().join("tank_arena_replay_wave_a1_meta_test.ttrep");
        let maze = MazeOptions::for_arena(4);
        let mut opts = BattleOptions::arena(4);
        opts.lives_per_tank = 3;
        opts.symmetry = MazeSymmetry::MirrorX;
        opts.airdrop_enabled = true;
        opts.storm_start_tick = Some(450);
        opts.mine_limit_per_tank = Some(4);
        opts.mine_ttl_ticks = Some(300);

        let mut rep = ArenaReplay::new(
            777,
            4,
            maze,
            vec!["A".into(), "B".into(), "C".into(), "D".into()],
        )
        .with_battle_options(&opts);
        rep.push_tick(&[TankInput::default(); 4]);
        rep.save_to_file(&tmp).unwrap();
        let raw = fs::read_to_string(&tmp).unwrap();
        assert!(raw.contains("lives=3\n"));
        assert!(raw.contains("symmetry=mirrorx\n"));
        assert!(raw.contains("airdrop=1\n"));
        assert!(raw.contains("storm=450\n"));
        assert!(raw.contains("mine_limit=4\n"));
        assert!(raw.contains("mine_ttl=300\n"));

        let loaded = ArenaReplay::load_from_file(&tmp).unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(loaded.lives_per_tank, 3);
        assert_eq!(loaded.symmetry, MazeSymmetry::MirrorX);
        assert!(loaded.airdrop_enabled);
        assert_eq!(loaded.storm_start_tick, Some(450));
        assert_eq!(loaded.mine_limit_per_tank, Some(4));
        assert_eq!(loaded.mine_ttl_ticks, Some(300));
    }

    #[test]
    fn telemetry_records_pre_death_2s_keyframes_and_bot_thoughts() {
        use tank_core::{Battle, Cell, Maze, TankPose};

        let passages = [
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
            (Cell::new(3, 0), Cell::new(4, 0)),
        ];
        let maze = Maze::from_passages(5, 1, &passages).unwrap();
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
            TankPose::new(Point::new(3.5 * s, 0.5 * s), 270.0),
            TankPose::new(Point::new(4.5 * s, 0.5 * s), 270.0),
        ];
        let mut battle =
            Battle::new_with_options(maze, BattleOptions::default(), &spawns).unwrap();
        let mut tel = MatchTelemetry::new(vec!["Shooter".into(), "Victim".into(), "Third".into()]);
        tel.record_thought(0, 1, 10, "瞄准中间目标！");
        tel.record_thought(0, 1, 11, "瞄准中间目标！"); // duplicate skipped
        tel.record_thought(0, 1, 60, "开火击杀！");

        let mut prev = battle.snapshot();
        let mut killed = false;
        for step in 0..120u32 {
            let fire_now = step == 55 || step == 57 || step == 59 || step == 61;
            let inputs = [
                TankInput {
                    fire: fire_now,
                    ..TankInput::default()
                },
                TankInput::default(),
                TankInput::default(),
            ];
            let report = battle.step(&inputs).unwrap();
            let after = battle.snapshot();
            tel.observe_with_inputs(&prev, &inputs, &after, &report.hits);
            prev = after;
            if !report.hits.is_empty() {
                killed = true;
                break;
            }
        }
        assert!(killed, "expected Victim to be killed after tick 55");
        assert_eq!(tel.recent_thoughts[0].len(), 2);
        assert_eq!(tel.events.len(), 1);
        let ev = &tel.events[0];
        assert_eq!(ev.victim, 1);
        assert_eq!(
            ev.pre_death_2s.len(),
            4,
            "death after tick 50 must include 4 keyframes (-50, -30, -15, -1)"
        );
        let dts: Vec<i64> = ev.pre_death_2s.iter().map(|k| k.dt).collect();
        assert_eq!(dts, vec![-50, -30, -15, -1]);
        for kf in &ev.pre_death_2s {
            assert!(kf.nearest_enemies.len() <= 2);
            assert!(kf.nearest_projectiles.len() <= 3);
        }
        // At -1 tick before death, the lethal bullet must appear in nearest_projectiles
        assert!(!ev.pre_death_2s.last().unwrap().nearest_projectiles.is_empty());

        let json = tel.to_json(&[1, 0, 0]);
        assert!(json.contains("\"pre_death_2s\":["));
        assert!(json.contains("\"dt\":-50"));
        assert!(json.contains("\"dt\":-1"));
        assert!(json.contains("\"thoughts\":[{\"round\":1,\"tick\":10,\"text\":\"瞄准中间目标！\"}"));
    }
}
