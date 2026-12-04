//! 公平观测协议（JSON-Line）：严格只序列化人类肉眼可见的战场信息。
//!
//! 采用「公共段落单次预序列化 + 折线共线拐点压缩 + 零分配单遍动作解析」，
//! 在 16 车满武器混战下显著降低单帧序列化耗时与 IPC 报文体积。

use std::fmt::Write;
use tank_core::config::TICK_HZ;
use tank_core::{
    AirdropReward, EquipmentKind, EquipmentSnapshot, Point, ProjectileKind, RenderSnapshot,
    RoundPhase, TankId, TankInput, TeamPing, TeamPingKind, ToroPhase, WeaponKind,
};

/// Bot SDK 观测协议版本号（v2 / v2.1 增量兼容：折线共线拐点简化 + 完整人类可见战术字段 + 生命/空投/毒雾 + 回合元信息）。
pub const PROTOCOL_VERSION: u32 = 2;

/// Bot 思考弹幕（CoT Danmaku）最大字符数限制。
pub const MAX_THOUGHT_CHARS: usize = 120;

/// `round_start` 可选附加对局元信息（帮助本地/联机外部 Bot 适配公平延迟与超时预算）。
#[derive(Clone, Copy, Debug)]
pub struct RoundStartMeta {
    pub delay_ticks: usize,
    pub timeout_ms: u64,
    pub tick_hz: u32,
}

impl Default for RoundStartMeta {
    fn default() -> Self {
        Self {
            delay_ticks: 0,
            timeout_ms: 25,
            tick_hz: TICK_HZ,
        }
    }
}

fn phase_str(phase: RoundPhase) -> &'static str {
    match phase {
        RoundPhase::Playing => "playing",
        RoundPhase::Aftermath { .. } => "aftermath",
        RoundPhase::Frozen { .. } => "frozen",
        RoundPhase::Reset { .. } => "reset",
    }
}

fn toro_phase_fields(phase: ToroPhase) -> (&'static str, u32) {
    match phase {
        ToroPhase::Ready => ("ready", 0),
        ToroPhase::Charging { ticks_left } => ("charging", ticks_left),
        ToroPhase::Running { ticks_left } => ("running", ticks_left),
    }
}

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

fn equipment_kind_str(eq: EquipmentKind) -> &'static str {
    match eq {
        EquipmentKind::Shield => "shield",
        EquipmentKind::ElToro => "el_toro",
        EquipmentKind::ElectroShield => "electro_shield",
    }
}

/// 将密集采样折线压缩为仅保留起点、反射拐点与终点的最小等距折线（零堆分配）。
///
/// `max_dev` 为允许的最大垂距偏差（像素）。激光/瞄准线直段偏离严格为 0，
/// 560 个子步点可无损压为 2~9 个拐点；弯曲死光弧线仍保持 < `max_dev` 的几何精度。
fn write_simplified_polyline(out: &mut String, points: &[Point], max_dev: f64) {
    out.push('[');
    let len = points.len();
    if len == 0 {
        out.push(']');
        return;
    }
    let _ = write!(out, "[{:.1},{:.1}]", points[0].x, points[0].y);
    if len == 1 {
        out.push(']');
        return;
    }
    let max_dev_sq = max_dev * max_dev;
    let mut anchor = points[0];
    let mut prev = points[1];
    for &curr in &points[2..] {
        let ax = prev.x - anchor.x;
        let ay = prev.y - anchor.y;
        let bx = curr.x - prev.x;
        let by = curr.y - prev.y;
        let dx = curr.x - anchor.x;
        let dy = curr.y - anchor.y;
        let len_sq = dx * dx + dy * dy;
        // 方向倒折或垂距超阈时，将 `prev` 作为拐点保留。
        let cross = ax * dy - ay * dx;
        let collinear = ax * bx + ay * by > 0.0 && cross * cross <= max_dev_sq * len_sq;
        if !collinear {
            let _ = write!(out, ",[{:.1},{:.1}]", prev.x, prev.y);
            anchor = prev;
        }
        prev = curr;
    }
    let last = points[len - 1];
    if (last.x - anchor.x).abs() > 1e-6 || (last.y - anchor.y).abs() > 1e-6 {
        let _ = write!(out, ",[{:.1},{:.1}]", last.x, last.y);
    }
    out.push(']');
}

fn write_mines_for_slot(out: &mut String, snapshot: &RenderSnapshot, slot: TankId) {
    let mut first_mine = true;
    for m in snapshot.mines() {
        // 严格过滤隐身地雷（opacity == 0 且非自己埋设的已隐藏地雷不可见）
        if m.opacity <= 0.0 && m.owner != slot {
            continue;
        }
        if !first_mine {
            out.push(',');
        }
        first_mine = false;
        let _ = write!(
            out,
            "{{\"owner\":{},\"x\":{:.2},\"y\":{:.2},\"armed\":{},\"detonation_left\":",
            m.owner, m.position.x, m.position.y, m.armed
        );
        match m.detonation_left {
            Some(left) => {
                let _ = write!(out, "{left}");
            }
            None => out.push_str("null"),
        }
        let _ = write!(out, ",\"trigger_radius\":{:.2}}}", m.trigger_radius);
    }
}

/// 回合开始时下发一次静态迷宫几何（不含任何 PRNG 种子或隐藏信息）。
pub fn encode_round_start(snapshot: &RenderSnapshot, slot: TankId) -> String {
    encode_round_start_with_meta(snapshot, slot, RoundStartMeta::default())
}

/// 回合开始时下发静态迷宫几何与对局配置元信息（协议版本、tick_hz、公平延迟与超时预算）。
pub fn encode_round_start_with_meta(
    snapshot: &RenderSnapshot,
    slot: TankId,
    meta: RoundStartMeta,
) -> String {
    let (w, h) = snapshot.dimensions();
    let mut s = String::with_capacity(2048);
    let _ = write!(
        s,
        "{{\"type\":\"round_start\",\"protocol_version\":{},\"slot\":{},\"tank_count\":{},\"round\":{},\"tick_hz\":{},\"delay_ticks\":{},\"timeout_ms\":{},\"maze\":{{\"width\":{},\"height\":{},\"scale\":{:.4},\"wall_thickness\":{:.4},\"walls\":[",
        PROTOCOL_VERSION,
        slot,
        snapshot.tanks().len(),
        snapshot.round_number(),
        meta.tick_hz,
        meta.delay_ticks,
        meta.timeout_ms,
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

/// 回合结束通知（无需回复，供自学习/强化学习 Bot 干净结算本回合奖励与重置状态）。
pub fn encode_round_end(round: u64, tick: u64, scores: &[u64]) -> String {
    let mut s = String::with_capacity(96 + scores.len() * 6);
    let _ = write!(
        s,
        "{{\"type\":\"round_end\",\"round\":{},\"tick\":{},\"scores\":[",
        round, tick
    );
    for (i, &score) in scores.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{score}");
    }
    s.push_str("]}");
    s
}

/// 单帧共享观测预序列化缓冲：同一 tick 下全场共享字段仅格式化 1 次，
/// 各外部 Bot 席位仅拼接 `self_id` 与专属可见 `mines`。
#[derive(Clone, Debug, Default)]
pub struct PreparedTickObservation {
    prefix_before_self: String,
    middle_before_mines: String,
    shared_mines: Option<String>,
    suffix_after_mines: String,
}

impl PreparedTickObservation {
    pub fn from_snapshot(snapshot: &RenderSnapshot) -> Self {
        let mut prepared = Self::default();
        prepared.prepare(snapshot);
        prepared
    }

    /// 复用内部分配缓冲重新预序列化一帧。
    pub fn prepare(&mut self, snapshot: &RenderSnapshot) {
        self.prefix_before_self.clear();
        self.middle_before_mines.clear();
        self.suffix_after_mines.clear();

        let _ = write!(
            self.prefix_before_self,
            "{{\"type\":\"tick\",\"tick\":{},\"round\":{},\"self_id\":",
            snapshot.tick(),
            snapshot.round_number(),
        );

        let mid = &mut self.middle_before_mines;
        let _ = write!(
            mid,
            ",\"phase\":\"{}\",\"frozen\":{},\"tanks\":[",
            phase_str(snapshot.phase()),
            snapshot.frozen()
        );
        for (i, t) in snapshot.tanks().iter().enumerate() {
            if i > 0 {
                mid.push(',');
            }
            let _ = write!(mid, "{{\"id\":{},\"team\":", t.id);
            match t.team {
                Some(tm) => {
                    let _ = write!(mid, "{tm}");
                }
                None => mid.push_str("null"),
            }
            let _ = write!(
                mid,
                ",\"x\":{:.2},\"y\":{:.2},\"angle\":{:.2},\"alive\":{},\"weapon\":\"{}\",\"live_bullets\":{},\"locked\":{},\"score\":{},\"lives\":{},\"invuln_ticks\":{},\"respawn_delay\":{}}}",
                t.pose.position.x,
                t.pose.position.y,
                t.pose.angle_deg,
                t.alive,
                weapon_str(t.weapon),
                t.live_bullets,
                t.control_locked,
                t.score,
                t.lives,
                t.invuln_ticks,
                t.respawn_delay
            );
        }
        mid.push_str("],\"bullets\":[");
        for (i, b) in snapshot.bullets().iter().enumerate() {
            if i > 0 {
                mid.push(',');
            }
            let _ = write!(
                mid,
                "{{\"owner\":{},\"x\":{:.2},\"y\":{:.2},\"vx\":{:.2},\"vy\":{:.2}}}",
                b.owner, b.position.x, b.position.y, b.velocity.x, b.velocity.y
            );
        }
        mid.push_str("],\"projectiles\":[");
        for (i, p) in snapshot.projectiles().iter().enumerate() {
            if i > 0 {
                mid.push(',');
            }
            let _ = write!(
                mid,
                "{{\"kind\":\"{}\",\"owner\":{},\"x\":{:.2},\"y\":{:.2},\"vx\":{:.2},\"vy\":{:.2},\"angle\":{:.1}",
                projectile_str(p.kind),
                p.owner,
                p.position.x,
                p.position.y,
                p.velocity.x,
                p.velocity.y,
                p.angle_deg
            );
            if p.kind == ProjectileKind::Homing {
                let _ = write!(mid, ",\"homing_active\":{},\"homing_target\":", p.homing_active);
                match p.homing_target {
                    Some(tid) => {
                        let _ = write!(mid, "{tid}");
                    }
                    None => mid.push_str("null"),
                }
            }
            mid.push('}');
        }
        mid.push_str("],\"crates\":[");
        for (i, c) in snapshot.crates().iter().enumerate() {
            if i > 0 {
                mid.push(',');
            }
            let wname = snapshot.crate_weapon(i).map_or("unknown", weapon_str);
            let _ = write!(
                mid,
                "{{\"x\":{:.2},\"y\":{:.2},\"landed\":{},\"weapon\":\"{}\"}}",
                c.position.x, c.position.y, c.landed, wname
            );
        }
        mid.push_str("],\"mines\":[");

        let has_hidden_mine = snapshot.mines().iter().any(|m| m.opacity <= 0.0);
        if has_hidden_mine {
            self.shared_mines = None;
        } else {
            let mut mines_buf = self.shared_mines.take().unwrap_or_default();
            mines_buf.clear();
            for (i, m) in snapshot.mines().iter().enumerate() {
                if i > 0 {
                    mines_buf.push(',');
                }
                let _ = write!(
                    mines_buf,
                    "{{\"owner\":{},\"x\":{:.2},\"y\":{:.2},\"armed\":{},\"detonation_left\":",
                    m.owner, m.position.x, m.position.y, m.armed
                );
                match m.detonation_left {
                    Some(left) => {
                        let _ = write!(mines_buf, "{left}");
                    }
                    None => mines_buf.push_str("null"),
                }
                let _ = write!(mines_buf, ",\"trigger_radius\":{:.2}}}", m.trigger_radius);
            }
            self.shared_mines = Some(mines_buf);
        }

        let suf = &mut self.suffix_after_mines;
        suf.push_str("],\"equipment\":[");
        for (i, eq) in snapshot.equipment().iter().enumerate() {
            if i > 0 {
                suf.push(',');
            }
            match *eq {
                EquipmentSnapshot::Shield {
                    owner,
                    radius,
                    impacts_left,
                    ..
                } => {
                    let _ = write!(
                        suf,
                        "{{\"owner\":{},\"kind\":\"shield\",\"radius\":{:.2},\"impacts_left\":{}}}",
                        owner, radius, impacts_left
                    );
                }
                EquipmentSnapshot::ElToro {
                    owner,
                    phase,
                    impacts_left,
                    ..
                } => {
                    let (phase_name, ticks_left) = toro_phase_fields(phase);
                    let _ = write!(
                        suf,
                        "{{\"owner\":{},\"kind\":\"el_toro\",\"phase\":\"{}\",\"ticks_left\":{},\"impacts_left\":{}}}",
                        owner, phase_name, ticks_left, impacts_left
                    );
                }
                EquipmentSnapshot::ElectroShield {
                    owner,
                    radius,
                    charges_left,
                    ticks_left,
                    ..
                } => {
                    let _ = write!(
                        suf,
                        "{{\"owner\":{},\"kind\":\"electro_shield\",\"radius\":{:.2},\"charges_left\":{},\"ticks_left\":{}}}",
                        owner, radius, charges_left, ticks_left
                    );
                }
            }
        }
        suf.push_str("],\"aimers\":[");
        for (i, a) in snapshot.aimers().iter().enumerate() {
            if i > 0 {
                suf.push(',');
            }
            let _ = write!(suf, "{{\"owner\":{},\"points\":", a.owner);
            write_simplified_polyline(suf, &a.points, 0.05);
            suf.push('}');
        }
        suf.push_str("],\"lasers\":[");
        for (i, l) in snapshot.lasers().iter().enumerate() {
            if i > 0 {
                suf.push(',');
            }
            let _ = write!(suf, "{{\"owner\":{},\"points\":", l.owner);
            write_simplified_polyline(suf, &l.points, 0.05);
            suf.push('}');
        }
        suf.push_str("],\"death_rays\":[");
        for (i, d) in snapshot.death_rays().iter().enumerate() {
            if i > 0 {
                suf.push(',');
            }
            let _ = write!(
                suf,
                "{{\"owner\":{},\"warmup_left\":{},\"active\":{},\"active_left\":{},\"points\":",
                d.owner,
                d.warmup_left,
                d.warmup_left == 0,
                d.active_left
            );
            // 死光弧线允许 0.2px 弦高简化，在保持视觉与避障精度的同时压减点数
            write_simplified_polyline(suf, &d.points, 0.2);
            suf.push('}');
        }
        suf.push_str("],\"airdrops\":[");
        for (i, d) in snapshot.airdrops().iter().enumerate() {
            if i > 0 {
                suf.push(',');
            }
            let (reward_kind, reward_name) = match d.reward {
                AirdropReward::Weapon(w) => ("weapon", weapon_str(w)),
                AirdropReward::Equipment(eq) => ("equipment", equipment_kind_str(eq)),
            };
            let _ = write!(
                suf,
                "{{\"x\":{:.2},\"y\":{:.2},\"ticks_left\":{},\"total_ticks\":{},\"landed\":{},\"reward_kind\":\"{}\",\"reward\":\"{}\"}}",
                d.position.x,
                d.position.y,
                d.ticks_left,
                d.total_ticks,
                d.ticks_left == 0,
                reward_kind,
                reward_name
            );
        }
        suf.push_str("],\"storm\":");
        match snapshot.storm() {
            Some(st) => {
                let _ = write!(
                    suf,
                    "{{\"x\":{:.2},\"y\":{:.2},\"radius\":{:.2},\"max_radius\":{:.2},\"active\":{},\"ticks_until_start\":{}}}",
                    st.center.x,
                    st.center.y,
                    st.radius,
                    st.max_radius,
                    st.active,
                    st.ticks_until_start
                );
            }
            None => suf.push_str("null"),
        }
        suf.push_str(",\"team_pings\":[");
    }

    /// 写入指定席位的完整 JSON 观测行到复用缓冲 `out`（不含队内信号）。
    pub fn encode_into(&self, snapshot: &RenderSnapshot, slot: TankId, out: &mut String) {
        self.encode_into_with_pings(snapshot, slot, &[], out);
    }

    /// 写入指定席位的完整 JSON 观测行（自动按队伍隔离过滤 `team_pings`，仅下发同队队友信号）。
    pub fn encode_into_with_pings(
        &self,
        snapshot: &RenderSnapshot,
        slot: TankId,
        team_pings: &[TeamPing],
        out: &mut String,
    ) {
        out.clear();
        let estimated = self.prefix_before_self.len()
            + 4
            + self.middle_before_mines.len()
            + self.shared_mines.as_ref().map_or(128, String::len)
            + self.suffix_after_mines.len()
            + 128;
        if out.capacity() < estimated {
            out.reserve(estimated - out.len());
        }
        out.push_str(&self.prefix_before_self);
        let _ = write!(out, "{slot}");
        out.push_str(&self.middle_before_mines);
        match &self.shared_mines {
            Some(shared) => out.push_str(shared),
            None => write_mines_for_slot(out, snapshot, slot),
        }
        out.push_str(&self.suffix_after_mines);
        if let Some(my_team) = snapshot.tanks().get(slot).and_then(|t| t.team) {
            let mut first = true;
            for p in team_pings {
                if p.team != my_team || p.sender == slot {
                    continue;
                }
                if !first {
                    out.push(',');
                }
                first = false;
                let _ = write!(
                    out,
                    "{{\"sender\":{},\"tick\":{},\"kind\":\"{}\"",
                    p.sender,
                    p.tick,
                    p.kind.as_str()
                );
                if let TeamPingKind::Focus { target } = p.kind {
                    let _ = write!(out, ",\"target\":{target}");
                }
                let _ = write!(out, ",\"x\":{:.1},\"y\":{:.1}}}", p.position.x, p.position.y);
            }
        }
        out.push_str("]}");
    }

    pub fn encode_for(&self, snapshot: &RenderSnapshot, slot: TankId) -> String {
        let mut s = String::new();
        self.encode_into(snapshot, slot, &mut s);
        s
    }

    pub fn encode_for_with_pings(
        &self,
        snapshot: &RenderSnapshot,
        slot: TankId,
        team_pings: &[TeamPing],
    ) -> String {
        let mut s = String::new();
        self.encode_into_with_pings(snapshot, slot, team_pings, &mut s);
        s
    }
}

/// 每 tick 仅序列化该视角可见的战场状态（向后兼容单席位便捷接口）。
pub fn encode_tick_observation(snapshot: &RenderSnapshot, slot: TankId) -> String {
    PreparedTickObservation::from_snapshot(snapshot).encode_for(snapshot, slot)
}

#[inline]
fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

#[inline]
fn parse_bool_or_one(bytes: &[u8], i: usize) -> bool {
    if bytes.get(i..i + 4) == Some(b"true") {
        return true;
    }
    if bytes.get(i) == Some(&b'1') {
        let next = bytes.get(i + 1).copied();
        return !next.map_or(false, |b| b.is_ascii_digit());
    }
    false
}

/// 外部 Bot 动作回复中可选附带的标准队内战术信号（仅 5 种公开语义，无私有载荷）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParsedPing {
    pub kind: TeamPingKind,
    pub position: Point,
}

fn parse_f64_at(bytes: &[u8], start: usize) -> Option<(f64, usize)> {
    let mut j = start;
    if j < bytes.len() && (bytes[j] == b'-' || bytes[j] == b'+') {
        j += 1;
    }
    let mut any_digit = false;
    while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
        if bytes[j].is_ascii_digit() {
            any_digit = true;
        }
        j += 1;
    }
    if !any_digit {
        return None;
    }
    let s = std::str::from_utf8(&bytes[start..j]).ok()?;
    let val = s.parse::<f64>().ok()?;
    val.is_finite().then_some((val, j))
}

fn parse_ping_object(bytes: &[u8], start: usize) -> Option<(ParsedPing, usize)> {
    if bytes.get(start) != Some(&b'{') {
        return None;
    }
    let mut end = start + 1;
    let mut depth = 1usize;
    while end < bytes.len() && depth > 0 {
        match bytes[end] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        end += 1;
    }
    let slice = &bytes[start + 1..end.saturating_sub(1)];
    let mut kind_str: Option<&[u8]> = None;
    let mut target: Option<usize> = None;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut i = 0usize;
    while i < slice.len() {
        if slice[i] != b'"' {
            i += 1;
            continue;
        }
        let ks = i + 1;
        let mut ke = ks;
        while ke < slice.len() && slice[ke] != b'"' {
            ke += 1;
        }
        if ke >= slice.len() {
            break;
        }
        let key = &slice[ks..ke];
        let colon = skip_ws(slice, ke + 1);
        if colon >= slice.len() || slice[colon] != b':' {
            i = ke + 1;
            continue;
        }
        let vs = skip_ws(slice, colon + 1);
        match key {
            b"kind" => {
                if slice.get(vs) == Some(&b'"') {
                    let s0 = vs + 1;
                    let mut s1 = s0;
                    while s1 < slice.len() && slice[s1] != b'"' {
                        s1 += 1;
                    }
                    kind_str = Some(&slice[s0..s1]);
                    i = (s1 + 1).min(slice.len());
                } else {
                    i = vs;
                }
            }
            b"target" => {
                let mut j = vs;
                let mut acc = 0usize;
                let mut any = false;
                while j < slice.len() && slice[j].is_ascii_digit() {
                    any = true;
                    acc = acc.saturating_mul(10).saturating_add((slice[j] - b'0') as usize);
                    j += 1;
                }
                if any {
                    target = Some(acc);
                }
                i = j;
            }
            b"x" => {
                if let Some((v, next)) = parse_f64_at(slice, vs) {
                    x = v;
                    i = next;
                } else {
                    i = vs;
                }
            }
            b"y" => {
                if let Some((v, next)) = parse_f64_at(slice, vs) {
                    y = v;
                    i = next;
                } else {
                    i = vs;
                }
            }
            _ => {
                i = vs;
            }
        }
    }
    let kind = match kind_str? {
        b"focus" => TeamPingKind::Focus { target: target? },
        b"hold_line" => TeamPingKind::HoldLine,
        b"take_crate" => TeamPingKind::TakeCrate,
        b"mine_warning" => TeamPingKind::MineWarning,
        b"retreat" => TeamPingKind::Retreat,
        _ => return None,
    };
    Some((
        ParsedPing {
            kind,
            position: Point::new(x, y),
        },
        end,
    ))
}

fn parse_hex4(bytes: &[u8], start: usize) -> Option<u16> {
    let slice = bytes.get(start..start + 4)?;
    let s = std::str::from_utf8(slice).ok()?;
    u16::from_str_radix(s, 16).ok()
}

fn parse_json_string_at(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let len = bytes.len();
    let mut i = start + 1;
    let mut chunk_start = i;
    let mut out = String::new();
    while i < len {
        match bytes[i] {
            b'"' => {
                if i > chunk_start {
                    out.push_str(&String::from_utf8_lossy(&bytes[chunk_start..i]));
                }
                return Some((out, i + 1));
            }
            b'\\' => {
                if i > chunk_start {
                    out.push_str(&String::from_utf8_lossy(&bytes[chunk_start..i]));
                }
                i += 1;
                if i >= len {
                    return None;
                }
                match bytes[i] {
                    b'"' => {
                        out.push('"');
                        i += 1;
                    }
                    b'\\' => {
                        out.push('\\');
                        i += 1;
                    }
                    b'/' => {
                        out.push('/');
                        i += 1;
                    }
                    b'b' => {
                        out.push('\u{0008}');
                        i += 1;
                    }
                    b'f' => {
                        out.push('\u{000C}');
                        i += 1;
                    }
                    b'n' => {
                        out.push('\n');
                        i += 1;
                    }
                    b'r' => {
                        out.push('\r');
                        i += 1;
                    }
                    b't' => {
                        out.push('\t');
                        i += 1;
                    }
                    b'u' => {
                        if let Some(code1) = parse_hex4(bytes, i + 1) {
                            i += 5;
                            if (0xD800..=0xDBFF).contains(&code1)
                                && bytes.get(i..i + 2) == Some(b"\\u")
                            {
                                if let Some(code2) = parse_hex4(bytes, i + 2) {
                                    if (0xDC00..=0xDFFF).contains(&code2) {
                                        let combined = 0x10000
                                            + ((u32::from(code1 - 0xD800)) << 10)
                                            + u32::from(code2 - 0xDC00);
                                        if let Some(ch) = char::from_u32(combined) {
                                            out.push(ch);
                                        }
                                        i += 6;
                                        chunk_start = i;
                                        continue;
                                    }
                                }
                            }
                            if let Some(ch) = char::from_u32(u32::from(code1)) {
                                out.push(ch);
                            }
                        } else {
                            i += 1;
                        }
                    }
                    other => {
                        out.push(char::from(other));
                        i += 1;
                    }
                }
                chunk_start = i;
            }
            _ => {
                i += 1;
            }
        }
    }
    None
}

fn skip_json_string_at(bytes: &[u8], start: usize) -> usize {
    if bytes.get(start) != Some(&b'"') {
        return start;
    }
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
        } else if bytes[i] == b'"' {
            return i + 1;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

/// 清洗并截断 Bot 思考弹幕（去除控制字符、合并空白、按 UTF-8 字符截断至 <= 120 字符）。
pub fn sanitize_thought(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut count = 0usize;
    let mut prev_space = true;
    for ch in raw.chars() {
        let normalized = if ch.is_control() || ch.is_whitespace() {
            ' '
        } else {
            ch
        };
        if normalized == ' ' {
            if prev_space {
                continue;
            }
            prev_space = true;
        } else {
            prev_space = false;
        }
        if count >= MAX_THOUGHT_CHARS {
            break;
        }
        out.push(normalized);
        count += 1;
    }
    while out.ends_with(' ') {
        out.pop();
    }
    (!out.is_empty()).then_some(out)
}

/// 解析动作行，提取可选 `"tick": N`、5 键布尔输入、可选 `"ping": {...}` 与可选 `"thought": "..."`。
pub fn parse_action_full(
    line: &str,
) -> (Option<u64>, TankInput, Option<ParsedPing>, Option<String>) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tick: Option<u64> = None;
    let mut input = TankInput::default();
    let mut ping: Option<ParsedPing> = None;
    let mut thought: Option<String> = None;
    let mut i = 0usize;

    while i < len {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let key_start = i + 1;
        let mut key_end = key_start;
        while key_end < len && bytes[key_end] != b'"' {
            if bytes[key_end] == b'\\' && key_end + 1 < len {
                key_end += 2;
            } else {
                key_end += 1;
            }
        }
        if key_end >= len {
            break;
        }
        let key = &bytes[key_start..key_end];
        let colon = skip_ws(bytes, key_end + 1);
        if colon >= len || bytes[colon] != b':' {
            i = key_end + 1;
            continue;
        }
        let val_start = skip_ws(bytes, colon + 1);
        match key {
            b"tick" => {
                let mut j = val_start;
                let mut acc = 0u64;
                let mut any = false;
                while j < len && bytes[j].is_ascii_digit() {
                    any = true;
                    acc = acc
                        .saturating_mul(10)
                        .saturating_add(u64::from(bytes[j] - b'0'));
                    j += 1;
                }
                if any {
                    tick = Some(acc);
                }
                i = j;
            }
            b"forward" | b"f" => {
                input.forward |= parse_bool_or_one(bytes, val_start);
                i = val_start;
            }
            b"backward" | b"b" => {
                input.backward |= parse_bool_or_one(bytes, val_start);
                i = val_start;
            }
            b"left" | b"l" => {
                input.left |= parse_bool_or_one(bytes, val_start);
                i = val_start;
            }
            b"right" | b"r" => {
                input.right |= parse_bool_or_one(bytes, val_start);
                i = val_start;
            }
            b"fire" | b"s" => {
                input.fire |= parse_bool_or_one(bytes, val_start);
                i = val_start;
            }
            b"ping" => {
                if let Some((parsed, next)) = parse_ping_object(bytes, val_start) {
                    ping = Some(parsed);
                    i = next;
                } else {
                    i = val_start;
                }
            }
            b"thought" => {
                if let Some((raw, next)) = parse_json_string_at(bytes, val_start) {
                    thought = sanitize_thought(&raw);
                    i = next;
                } else {
                    i = val_start;
                }
            }
            _ => {
                if bytes.get(val_start) == Some(&b'"') {
                    i = skip_json_string_at(bytes, val_start);
                } else {
                    i = val_start;
                }
            }
        }
    }
    (tick, input, ping, thought)
}

/// 解析动作行，提取可选 `"tick": N`、5 键布尔输入以及可选标准 `"ping": {...}`（零堆分配）。
pub fn parse_action_with_tick_and_ping(line: &str) -> (Option<u64>, TankInput, Option<ParsedPing>) {
    let (tick, input, ping, _) = parse_action_full(line);
    (tick, input, ping)
}

/// 解析动作行并提取可选的 `"tick": N` 字段（零堆分配单遍字节扫描）。
pub fn parse_action_with_tick(line: &str) -> (Option<u64>, TankInput) {
    let (tick, input, _) = parse_action_with_tick_and_ping(line);
    (tick, input)
}

/// 解析外部 Bot 输出的 JSON 动作行（仅接受与人类键盘等价的 5 个布尔按键）。
pub fn parse_action_line(line: &str) -> TankInput {
    parse_action_with_tick(line).1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_compact_action_json() {
        let (t1, a) =
            parse_action_with_tick(r#"  {"tick": 42, "forward": true, "left": true, "fire": false} "#);
        assert_eq!(t1, Some(42));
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
        let (t2, b) = parse_action_with_tick(r#"{"b":1,"r":1,"s":1}"#);
        assert_eq!(t2, None);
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

    #[test]
    fn simplifies_collinear_laser_substeps_while_preserving_bounces() {
        // 两段直行共 200 点，中间在 (100, 0) 发生 90° 反弹
        let mut pts = Vec::new();
        for i in 0..=100 {
            pts.push(Point::new(i as f64, 0.0));
        }
        for i in 1..=100 {
            pts.push(Point::new(100.0, i as f64));
        }
        let mut out = String::new();
        write_simplified_polyline(&mut out, &pts, 0.05);
        assert_eq!(out, "[[0.0,0.0],[100.0,0.0],[100.0,100.0]]");
    }

    #[test]
    fn prepared_observation_matches_single_slot_encoding() {
        let opts = tank_core::BattleOptions::arena(4);
        let maze = tank_core::MazeOptions::for_arena(4);
        let battle =
            tank_core::Battle::new_random_round_with_options(4, opts, Some(maze), 123).unwrap();
        let snap = battle.snapshot();
        let prepared = PreparedTickObservation::from_snapshot(&snap);
        for slot in 0..4 {
            let line = prepared.encode_for(&snap, slot);
            assert_eq!(line, encode_tick_observation(&snap, slot));
            assert!(line.contains("\"phase\":\"playing\""));
        }
        let rs = encode_round_start_with_meta(
            &snap,
            0,
            RoundStartMeta {
                delay_ticks: 3,
                timeout_ms: 25,
                tick_hz: 25,
            },
        );
        assert!(rs.contains("\"protocol_version\":2"));
        assert!(rs.contains("\"delay_ticks\":3"));
        assert!(rs.contains("\"timeout_ms\":25"));
        let re = encode_round_end(1, 320, &[2, 1, 0, 0]);
        assert_eq!(re, r#"{"type":"round_end","round":1,"tick":320,"scores":[2,1,0,0]}"#);
    }

    #[test]
    fn encodes_team_pings_isolated_and_parses_optional_ping() {
        let mut opts = tank_core::BattleOptions::arena(4);
        opts.teams[0] = Some(1);
        opts.teams[1] = Some(1);
        opts.teams[2] = Some(2);
        opts.teams[3] = Some(2);
        let maze = tank_core::MazeOptions::for_arena(4);
        let battle =
            tank_core::Battle::new_random_round_with_options(4, opts, Some(maze), 77).unwrap();
        let snap = battle.snapshot();
        let prepared = PreparedTickObservation::from_snapshot(&snap);
        let pings = [
            TeamPing {
                sender: 0,
                team: 1,
                tick: 5,
                kind: TeamPingKind::MineWarning,
                position: Point::new(88.5, 42.0),
            },
            TeamPing {
                sender: 2,
                team: 2,
                tick: 5,
                kind: TeamPingKind::Focus { target: 0 },
                position: Point::new(10.0, 20.0),
            },
        ];
        // slot 1（队 1）只能看到队友 0 的 mine_warning，看不到敌队 2 的 focus
        let obs1 = prepared.encode_for_with_pings(&snap, 1, &pings);
        assert!(obs1.contains("\"kind\":\"mine_warning\""));
        assert!(!obs1.contains("\"kind\":\"focus\""));
        // slot 0（发送者本人）不回显自己发出的 ping
        let obs0 = prepared.encode_for_with_pings(&snap, 0, &pings);
        assert!(obs0.contains("\"team_pings\":[]"));

        let (t, inp, parsed_ping) = parse_action_with_tick_and_ping(
            r#"{"tick":19,"f":1,"s":0,"ping":{"kind":"focus","target":3,"x":123.5,"y":45.0}}"#,
        );
        assert_eq!(t, Some(19));
        assert!(inp.forward && !inp.fire);
        let pp = parsed_ping.expect("ping parsed");
        assert_eq!(pp.kind, TeamPingKind::Focus { target: 3 });
        assert_eq!(pp.position, Point::new(123.5, 45.0));
    }

    #[test]
    fn parses_thought_with_escapes_truncation_and_no_key_injection() {
        // Contains escaped quotes and a fake `"fire":true` inside thought — must NOT set fire=true
        let line = r#"{"tick":88,"forward":true,"fire":false,"thought":"绕后包抄！\n不要误判 \"fire\":true 哦\t\u4e2d\u6587"}"#;
        let (tick, inp, ping, thought) = parse_action_full(line);
        assert_eq!(tick, Some(88));
        assert!(inp.forward && !inp.fire);
        assert!(ping.is_none());
        assert_eq!(
            thought.as_deref(),
            Some("绕后包抄！ 不要误判 \"fire\":true 哦 中文")
        );

        // UTF-8 multi-byte truncation to <= 120 chars
        let long_cn = "冲".repeat(150);
        let line_long = format!(r#"{{"thought":"{long_cn}","right":1}}"#);
        let (_, inp2, _, thought2) = parse_action_full(&line_long);
        assert!(inp2.right);
        let t2 = thought2.expect("truncated thought");
        assert_eq!(t2.chars().count(), MAX_THOUGHT_CHARS);
        assert!(t2.chars().all(|c| c == '冲'));

        // Whitespace/control-only thought becomes None
        let (_, _, _, empty_t) = parse_action_full(r#"{"thought":"  \n\t  ","f":1}"#);
        assert!(empty_t.is_none());
    }

    #[test]
    fn encodes_lives_invuln_respawn_airdrops_and_storm_in_tick_observation() {
        let mut opts = tank_core::BattleOptions::arena(2);
        opts.lives_per_tank = 3;
        opts.airdrop_enabled = true;
        opts.storm_start_tick = Some(10);
        let maze = tank_core::MazeOptions::for_arena(2);
        let mut battle =
            tank_core::Battle::new_random_round_with_options(2, opts, Some(maze), 42).unwrap();
        let mut saw_airdrop = false;
        let mut saw_storm = false;
        for _ in 0..220 {
            battle.step(&[TankInput::default(); 2]).unwrap();
            let snap = battle.snapshot();
            let obs = encode_tick_observation(&snap, 0);
            assert!(obs.contains("\"lives\":3"));
            assert!(obs.contains("\"invuln_ticks\":"));
            assert!(obs.contains("\"respawn_delay\":"));
            assert!(obs.contains("\"airdrops\":["));
            assert!(obs.contains("\"storm\":{"));
            if !snap.airdrops().is_empty() {
                assert!(obs.contains("\"reward_kind\":"));
                assert!(obs.contains("\"ticks_left\":"));
                saw_airdrop = true;
            }
            if snap.storm().is_some_and(|s| s.active) {
                assert!(obs.contains("\"active\":true"));
                saw_storm = true;
            }
            if saw_airdrop && saw_storm {
                break;
            }
        }
        assert!(saw_airdrop, "expected airdrop serialized in obs");
        assert!(saw_storm, "expected active storm serialized in obs");

        // When storm is disabled, storm field must be null
        let classic_opts = tank_core::BattleOptions::arena(2);
        let b2 = tank_core::Battle::new_random_round_with_options(2, classic_opts, Some(maze), 7)
            .unwrap();
        let obs2 = encode_tick_observation(&b2.snapshot(), 0);
        assert!(obs2.contains("\"airdrops\":[],\"storm\":null,\"team_pings\":[]"));
    }
}
