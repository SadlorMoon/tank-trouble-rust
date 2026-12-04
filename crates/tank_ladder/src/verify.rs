//! 确定性 `.ttrep` 防作弊重放验真器。
//!
//! 从零解析 `.ttrep`（兼容 `tank_arena` 导出的单段 `TTREP_V1` 与镜像 BO2N 多段 `TTREP_V1`），
//! 按头信息参数构造 `tank_core::Battle` 逐回合、逐帧重放并计算 64 位 FNV-1a 状态校验和。
//! 任何输入位篡改、头信息损坏或声称校验和不匹配均返回 `valid: false`。

use std::fmt::Write as _;

use tank_arena::replay_io::{decode_input_byte, ArenaReplay};
use tank_core::config::TICK_HZ;
use tank_core::{
    Battle, BattleOptions, CrateSettings, FriendlyFirePolicy, Hit, MazeOptions, MazeSymmetry,
    RuleProfile, TankInput, MAX_TANKS,
};

use crate::schema::VerifiedReplayResult;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// 解析后的单段 `.ttrep` 回放数据。
#[derive(Clone, Debug)]
pub struct ParsedTtrepSegment {
    pub seed: u64,
    pub tank_count: usize,
    pub maze: MazeOptions,
    pub bot_names: Vec<String>,
    pub teams: Vec<Option<u8>>,
    pub seat_map: Option<Vec<usize>>,
    pub rule_profile: RuleProfile,
    pub friendly_fire: FriendlyFirePolicy,
    pub round_timeout_ticks: Option<u32>,
    pub crates: CrateSettings,
    pub lives_per_tank: u8,
    pub symmetry: MazeSymmetry,
    pub airdrop_enabled: bool,
    pub storm_start_tick: Option<u32>,
    pub mine_limit_per_tank: Option<u8>,
    pub mine_ttl_ticks: Option<u32>,
    pub embedded_checksum: Option<String>,
    pub frames: Vec<u8>,
}

impl ParsedTtrepSegment {
    pub fn tick_count(&self) -> usize {
        self.frames.len().checked_div(self.tank_count).unwrap_or(0)
    }

    pub fn battle_options(&self) -> BattleOptions {
        let mut opts = BattleOptions::arena(self.tank_count);
        opts.rule_profile = self.rule_profile;
        opts.friendly_fire = self.friendly_fire;
        opts.round_timeout_ticks = self.round_timeout_ticks;
        opts.crates = self.crates;
        opts.lives_per_tank = self.lives_per_tank.clamp(1, 5);
        opts.symmetry = self.symmetry;
        opts.airdrop_enabled = self.airdrop_enabled;
        opts.storm_start_tick = self.storm_start_tick;
        opts.mine_limit_per_tank = self.mine_limit_per_tank;
        opts.mine_ttl_ticks = self.mine_ttl_ticks;
        for (slot, team) in self.teams.iter().take(MAX_TANKS).enumerate() {
            opts.teams[slot] = *team;
        }
        opts
    }
}

/// 将 `tank_arena::replay_io::ArenaReplay` 格式化为标准 `TTREP_V1` 文本。
pub fn format_arena_replay(
    replay: &ArenaReplay,
    options: Option<&BattleOptions>,
    seat_map: Option<&[usize]>,
) -> String {
    let mut out = String::with_capacity(256 + replay.frames.len() * 2);
    let _ = writeln!(out, "TTREP_V1");
    let _ = writeln!(out, "seed={}", replay.seed);
    let _ = writeln!(out, "tanks={}", replay.tank_count);
    let _ = writeln!(
        out,
        "maze={}x{}:{}",
        replay.maze.width,
        replay.maze.height,
        u8::from(replay.maze.open_dead_ends)
    );
    let _ = writeln!(out, "bots={}", replay.bot_names.join(","));
    if replay.teams.iter().any(Option::is_some) {
        out.push_str("teams=");
        for (idx, team) in replay.teams.iter().take(replay.tank_count).enumerate() {
            if idx > 0 {
                out.push(',');
            }
            let _ = write!(out, "{}", team.unwrap_or(0));
        }
        out.push('\n');
    }
    if let Some(map) = seat_map {
        if map.len() == replay.tank_count {
            out.push_str("seat_map=");
            for (idx, &canonical) in map.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{canonical}");
            }
            out.push('\n');
        }
    }
    if let Some(opts) = options {
        if opts.rule_profile != RuleProfile::ArenaBalanced {
            let _ = writeln!(out, "rule_profile=classic");
        }
        if opts.friendly_fire != FriendlyFirePolicy::Full {
            let tag = match opts.friendly_fire {
                FriendlyFirePolicy::Full => "full",
                FriendlyFirePolicy::SelfOnly => "self_only",
                FriendlyFirePolicy::Off => "off",
            };
            let _ = writeln!(out, "friendly_fire={tag}");
        }
        let default_arena = BattleOptions::arena(replay.tank_count);
        if opts.round_timeout_ticks != default_arena.round_timeout_ticks {
            match opts.round_timeout_ticks {
                Some(t) => {
                    let _ = writeln!(out, "round_timeout={t}");
                }
                None => {
                    let _ = writeln!(out, "round_timeout=none");
                }
            }
        }
        if opts.crates != default_arena.crates {
            let _ = writeln!(
                out,
                "crates={}:{}",
                opts.crates.max_crates(),
                opts.crates.spawn_interval_multiplier()
            );
        }
    }
    if replay.lives_per_tank != 1 {
        let _ = writeln!(out, "lives={}", replay.lives_per_tank);
    }
    if replay.symmetry != MazeSymmetry::None {
        let sym = match replay.symmetry {
            MazeSymmetry::None => "none",
            MazeSymmetry::MirrorX => "mirrorx",
            MazeSymmetry::Point180 => "point180",
        };
        let _ = writeln!(out, "symmetry={sym}");
    }
    if replay.airdrop_enabled {
        let _ = writeln!(out, "airdrop=1");
    }
    if let Some(storm) = replay.storm_start_tick {
        let _ = writeln!(out, "storm={storm}");
    }
    if let Some(limit) = replay.mine_limit_per_tank {
        let _ = writeln!(out, "mine_limit={limit}");
    }
    if let Some(ttl) = replay.mine_ttl_ticks {
        let _ = writeln!(out, "mine_ttl={ttl}");
    }
    out.push_str("hex=");
    for &b in &replay.frames {
        let _ = write!(out, "{b:02x}");
    }
    out.push('\n');
    out
}

/// 标准化校验和文本（去除可选 `0x`/`0X` 前缀与空白并转小写）。
pub fn normalize_checksum(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    stripped.to_ascii_lowercase()
}

fn parse_symmetry_tag(raw: &str) -> Result<MazeSymmetry, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" => Ok(MazeSymmetry::None),
        "mirrorx" | "mirror_x" => Ok(MazeSymmetry::MirrorX),
        "point180" | "point_180" => Ok(MazeSymmetry::Point180),
        other => Err(format!("未知 symmetry 参数: `{other}`")),
    }
}

fn parse_rule_profile(raw: &str) -> Result<RuleProfile, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "arena" | "arena_balanced" | "arenabalanced" => Ok(RuleProfile::ArenaBalanced),
        "classic" | "classic4399" | "classic_4399" => Ok(RuleProfile::Classic4399),
        other => Err(format!("未知 rule_profile 参数: `{other}`")),
    }
}

fn parse_friendly_fire(raw: &str) -> Result<FriendlyFirePolicy, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "full" => Ok(FriendlyFirePolicy::Full),
        "self_only" | "selfonly" | "self" => Ok(FriendlyFirePolicy::SelfOnly),
        "off" | "none" => Ok(FriendlyFirePolicy::Off),
        other => Err(format!("未知 friendly_fire 参数: `{other}`")),
    }
}

/// 解析 `.ttrep` 字符串（支持单段标准 `TTREP_V1` 与多段镜像赛 `TTREP_V1`）。
pub fn parse_ttrep_segments(ttrep_text: &str) -> Result<Vec<ParsedTtrepSegment>, String> {
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    for raw_line in ttrep_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "TTREP_V1" {
            blocks.push(Vec::new());
            continue;
        }
        let Some(current) = blocks.last_mut() else {
            return Err("缺少有效魔数头 `TTREP_V1`".to_string());
        };
        current.push(line);
    }

    if blocks.is_empty() {
        return Err("回放内容为空或缺少 `TTREP_V1` 头".to_string());
    }

    let mut parsed = Vec::with_capacity(blocks.len());
    for (seg_idx, lines) in blocks.into_iter().enumerate() {
        parsed.push(
            parse_single_segment(&lines)
                .map_err(|e| format!("回放段 #{}: {e}", seg_idx + 1))?,
        );
    }
    Ok(parsed)
}

fn parse_single_segment(lines: &[&str]) -> Result<ParsedTtrepSegment, String> {
    let mut seed: Option<u64> = None;
    let mut tank_count: Option<usize> = None;
    let mut maze: Option<MazeOptions> = None;
    let mut bot_names: Vec<String> = Vec::new();
    let mut teams: Vec<Option<u8>> = Vec::new();
    let mut seat_map: Option<Vec<usize>> = None;
    let mut rule_profile: Option<RuleProfile> = None;
    let mut friendly_fire = FriendlyFirePolicy::Full;
    let mut explicit_timeout: Option<Option<u32>> = None;
    let mut explicit_crates: Option<CrateSettings> = None;
    let mut lives_per_tank = 1u8;
    let mut symmetry = MazeSymmetry::None;
    let mut airdrop_enabled = false;
    let mut storm_start_tick: Option<u32> = None;
    let mut mine_limit_per_tank: Option<u8> = None;
    let mut mine_ttl_ticks: Option<u32> = None;
    let mut embedded_checksum: Option<String> = None;
    let mut hex_seen = false;
    let mut frames: Vec<u8> = Vec::new();

    for &line in lines {
        if let Some(v) = line.strip_prefix("seed=") {
            seed = Some(v.trim().parse::<u64>().map_err(|_| format!("无效 seed: `{v}`"))?);
        } else if let Some(v) = line.strip_prefix("tanks=") {
            let n = v
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("无效 tanks: `{v}`"))?;
            if !(1..=MAX_TANKS).contains(&n) {
                return Err(format!("tanks 超出范围 1..={MAX_TANKS}: {n}"));
            }
            tank_count = Some(n);
        } else if let Some(v) = line.strip_prefix("maze=") {
            let mut parts = v.split(':');
            let dims = parts.next().ok_or_else(|| "maze 格式错误".to_string())?;
            let open_str = parts.next().ok_or_else(|| "maze 缺少 open_dead_ends 标记".to_string())?;
            let mut wh = dims.split('x');
            let w = wh
                .next()
                .and_then(|x| x.parse::<u32>().ok())
                .ok_or_else(|| format!("无效 maze 宽度: `{v}`"))?;
            let h = wh
                .next()
                .and_then(|x| x.parse::<u32>().ok())
                .ok_or_else(|| format!("无效 maze 高度: `{v}`"))?;
            if w == 0 || h == 0 {
                return Err(format!("maze 尺寸必须为正整数: {w}x{h}"));
            }
            let open_dead_ends = match open_str.trim() {
                "1" | "true" => true,
                "0" | "false" => false,
                other => return Err(format!("无效 maze open_dead_ends 标记: `{other}`")),
            };
            maze = Some(MazeOptions {
                width: w,
                height: h,
                open_dead_ends,
            });
        } else if let Some(v) = line.strip_prefix("bots=") {
            bot_names = v.split(',').map(|s| s.trim().to_string()).collect();
        } else if let Some(v) = line.strip_prefix("teams=") {
            teams = v
                .split(',')
                .map(|part| match part.trim().parse::<u8>() {
                    Ok(t) if (1..=4).contains(&t) => Some(t),
                    _ => None,
                })
                .collect();
        } else if let Some(v) = line.strip_prefix("seat_map=") {
            let parsed_map: Result<Vec<usize>, _> =
                v.split(',').map(|p| p.trim().parse::<usize>()).collect();
            seat_map = Some(parsed_map.map_err(|_| format!("无效 seat_map: `{v}`"))?);
        } else if let Some(v) = line.strip_prefix("rule_profile=") {
            rule_profile = Some(parse_rule_profile(v)?);
        } else if let Some(v) = line.strip_prefix("friendly_fire=") {
            friendly_fire = parse_friendly_fire(v)?;
        } else if let Some(v) = line.strip_prefix("round_timeout=") {
            let t = v.trim();
            if t.eq_ignore_ascii_case("none") || t == "0" {
                explicit_timeout = Some(None);
            } else {
                let ticks = t
                    .parse::<u32>()
                    .map_err(|_| format!("无效 round_timeout: `{t}`"))?;
                explicit_timeout = Some(Some(ticks));
            }
        } else if let Some(v) = line.strip_prefix("crates=") {
            let mut parts = v.split(':');
            let max_c = parts
                .next()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .ok_or_else(|| format!("无效 crates 上限: `{v}`"))?;
            let mult = parts
                .next()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .ok_or_else(|| format!("无效 crates 间隔倍率: `{v}`"))?;
            explicit_crates = Some(CrateSettings::new(max_c, mult));
        } else if let Some(v) = line.strip_prefix("lives=") {
            let n = v
                .trim()
                .parse::<u8>()
                .map_err(|_| format!("无效 lives: `{v}`"))?;
            lives_per_tank = n.clamp(1, 5);
        } else if let Some(v) = line.strip_prefix("symmetry=") {
            symmetry = parse_symmetry_tag(v)?;
        } else if let Some(v) = line.strip_prefix("airdrop=") {
            let t = v.trim();
            airdrop_enabled = t == "1" || t.eq_ignore_ascii_case("true");
        } else if let Some(v) = line.strip_prefix("storm=") {
            storm_start_tick = Some(
                v.trim()
                    .parse::<u32>()
                    .map_err(|_| format!("无效 storm: `{v}`"))?,
            );
        } else if let Some(v) = line.strip_prefix("mine_limit=") {
            mine_limit_per_tank = Some(
                v.trim()
                    .parse::<u8>()
                    .map_err(|_| format!("无效 mine_limit: `{v}`"))?,
            );
        } else if let Some(v) = line.strip_prefix("mine_ttl=") {
            mine_ttl_ticks = Some(
                v.trim()
                    .parse::<u32>()
                    .map_err(|_| format!("无效 mine_ttl: `{v}`"))?,
            );
        } else if let Some(v) = line.strip_prefix("checksum=") {
            embedded_checksum = Some(normalize_checksum(v));
        } else if line.starts_with("pings=") {
            // 团队信号仅用于观战/遥测展示，不影响确定性物理输入重放
        } else if let Some(hex) = line.strip_prefix("hex=") {
            hex_seen = true;
            let trimmed = hex.trim();
            if trimmed.len() % 2 != 0 {
                return Err(format!("hex 输入流长度为奇数 ({})，存在截断或篡改", trimmed.len()));
            }
            let bytes = trimmed.as_bytes();
            frames.reserve(bytes.len() / 2);
            for pair in bytes.chunks_exact(2) {
                let s = std::str::from_utf8(pair).map_err(|_| "hex 包含非 UTF-8 字符".to_string())?;
                let b = u8::from_str_radix(s, 16)
                    .map_err(|_| format!("hex 包含非法字节 `{s}`"))?;
                if (b & !0x1f) != 0 {
                    return Err(format!(
                        "输入字节 `0x{b:02x}` 包含未定义高位比特（合法位掩码仅 0x00..=0x1f）"
                    ));
                }
                frames.push(b);
            }
        }
    }

    let seed = seed.ok_or_else(|| "缺少必需字段 `seed=`".to_string())?;
    let tank_count = tank_count.ok_or_else(|| "缺少必需字段 `tanks=`".to_string())?;
    let maze = maze.unwrap_or_else(|| MazeOptions::for_arena(tank_count));
    if !hex_seen {
        return Err("缺少必需字段 `hex=`".to_string());
    }
    if frames.is_empty() {
        return Err("回放不包含任何输入帧（0 ticks）".to_string());
    }
    if frames.len() % tank_count != 0 {
        return Err(format!(
            "输入字节数 {} 无法整除坦克数 {}，回放可能被截断或篡改",
            frames.len(),
            tank_count
        ));
    }

    if bot_names.len() < tank_count {
        for slot in bot_names.len()..tank_count {
            bot_names.push(format!("Tank-{}", slot + 1));
        }
    } else {
        bot_names.truncate(tank_count);
    }
    teams.resize(tank_count, None);

    if let Some(ref map) = seat_map {
        if map.len() != tank_count {
            return Err(format!(
                "seat_map 长度 ({}) 与坦克数 ({tank_count}) 不匹配",
                map.len()
            ));
        }
        let mut seen = vec![false; tank_count];
        for &target in map {
            if target >= tank_count || seen[target] {
                return Err("seat_map 不是合法的席位排列".to_string());
            }
            seen[target] = true;
        }
    }

    let profile = rule_profile.unwrap_or(RuleProfile::ArenaBalanced);
    let default_arena = BattleOptions::arena(tank_count);
    let round_timeout_ticks = explicit_timeout.unwrap_or(match profile {
        RuleProfile::ArenaBalanced => Some(60 * TICK_HZ),
        RuleProfile::Classic4399 => None,
    });
    let crates = explicit_crates.unwrap_or(match profile {
        RuleProfile::ArenaBalanced => default_arena.crates,
        RuleProfile::Classic4399 => CrateSettings::default(),
    });

    Ok(ParsedTtrepSegment {
        seed,
        tank_count,
        maze,
        bot_names,
        teams,
        seat_map,
        rule_profile: profile,
        friendly_fire,
        round_timeout_ticks,
        crates,
        lives_per_tank,
        symmetry,
        airdrop_enabled,
        storm_start_tick,
        mine_limit_per_tank,
        mine_ttl_ticks,
        embedded_checksum,
        frames,
    })
}

fn invalid_result(reason: impl Into<String>, claimed_checksum: Option<&str>) -> VerifiedReplayResult {
    VerifiedReplayResult {
        valid: false,
        reason: reason.into(),
        tank_count: 0,
        rounds: 0,
        total_ticks: 0,
        participants: Vec::new(),
        teams: Vec::new(),
        scores: Vec::new(),
        final_checksum: String::new(),
        claimed_checksum: claimed_checksum.map(str::to_string),
    }
}

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn simulate_segment(seg: &ParsedTtrepSegment) -> Result<(usize, usize, Vec<u64>, u64), String> {
    let battle_opts = seg.battle_options();
    let mut battle = Battle::new_random_round_with_options(
        seg.tank_count,
        battle_opts,
        Some(seg.maze),
        seg.seed,
    )
    .map_err(|e| format!("初始化确定性战场失败: {e}"))?;

    let ticks = seg.tick_count();
    let mut inputs = vec![TankInput::default(); seg.tank_count];
    let mut hits: Vec<Hit> = Vec::new();
    let mut max_round_active = 1u64;

    for tick_idx in 0..ticks {
        max_round_active = max_round_active.max(battle.round_number());
        let base = tick_idx * seg.tank_count;
        for slot in 0..seg.tank_count {
            inputs[slot] = decode_input_byte(seg.frames[base + slot]);
        }
        battle
            .step_into(&inputs, &mut hits)
            .map_err(|e| format!("第 {tick_idx} 帧重放失败: {e}"))?;
    }

    let checksum = battle.state_checksum();
    let scores = battle.scores().to_vec();
    Ok((max_round_active as usize, ticks, scores, checksum))
}

fn resolve_canonical_slot(
    seg: &ParsedTtrepSegment,
    slot: usize,
    canonical_participants: &[String],
    used_canonical: &mut [bool],
) -> usize {
    if let Some(ref map) = seg.seat_map {
        return map[slot];
    }
    if let Some(name) = seg.bot_names.get(slot) {
        if let Some(idx) = canonical_participants
            .iter()
            .enumerate()
            .find(|&(i, cand)| !used_canonical[i] && cand == name)
            .map(|(i, _)| i)
        {
            used_canonical[idx] = true;
            return idx;
        }
    }
    slot
}

/// 确定性 `.ttrep` 防作弊重放验真入口。
///
/// 完整重放每一回合与每一帧，计算最终 16 位十六进制 FNV-1a 校验和并与可选 `claimed_checksum` 比对。
pub fn verify_ttrep_replay(
    ttrep_text: &str,
    claimed_checksum: Option<&str>,
) -> VerifiedReplayResult {
    let segments = match parse_ttrep_segments(ttrep_text) {
        Ok(segs) => segs,
        Err(err) => return invalid_result(err, claimed_checksum),
    };

    let first = &segments[0];
    let tank_count = first.tank_count;
    let participants = first.bot_names.clone();
    let teams = first.teams.clone();

    if segments.len() == 1 {
        let (rounds, total_ticks, scores, checksum_u64) = match simulate_segment(first) {
            Ok(res) => res,
            Err(err) => return invalid_result(err, claimed_checksum),
        };
        let final_checksum = format!("{checksum_u64:016x}");

        if let Some(ref embedded) = first.embedded_checksum {
            if embedded != &final_checksum {
                return VerifiedReplayResult {
                    valid: false,
                    reason: format!(
                        "内嵌校验和不匹配（疑似篡改）: expected={embedded}, computed={final_checksum}"
                    ),
                    tank_count,
                    rounds,
                    total_ticks,
                    participants,
                    teams,
                    scores,
                    final_checksum,
                    claimed_checksum: claimed_checksum.map(str::to_string),
                };
            }
        }

        if let Some(claimed) = claimed_checksum {
            let norm = normalize_checksum(claimed);
            if norm != final_checksum {
                return VerifiedReplayResult {
                    valid: false,
                    reason: format!(
                        "校验和不匹配（疑似篡改）: claimed={norm}, computed={final_checksum}"
                    ),
                    tank_count,
                    rounds,
                    total_ticks,
                    participants,
                    teams,
                    scores,
                    final_checksum,
                    claimed_checksum: Some(claimed.to_string()),
                };
            }
        }

        return VerifiedReplayResult {
            valid: true,
            reason: "ok".to_string(),
            tank_count,
            rounds,
            total_ticks,
            participants,
            teams,
            scores,
            final_checksum,
            claimed_checksum: claimed_checksum.map(str::to_string),
        };
    }

    // 多段镜像赛重放：逐段验证并按 canonical 席位汇总比分与确定性组合校验和
    let mut total_rounds = 0usize;
    let mut total_ticks = 0usize;
    let mut agg_scores = vec![0u64; tank_count];
    let mut combined_hash = FNV_OFFSET_BASIS;

    for (seg_idx, seg) in segments.iter().enumerate() {
        if seg.tank_count != tank_count {
            return invalid_result(
                format!(
                    "回放段 #{} 坦克数 ({}) 与首段 ({tank_count}) 不一致",
                    seg_idx + 1,
                    seg.tank_count
                ),
                claimed_checksum,
            );
        }
        let (rounds, ticks, seg_scores, seg_checksum) = match simulate_segment(seg) {
            Ok(res) => res,
            Err(err) => return invalid_result(format!("回放段 #{}: {err}", seg_idx + 1), claimed_checksum),
        };
        if let Some(ref embedded) = seg.embedded_checksum {
            let seg_hex = format!("{seg_checksum:016x}");
            if embedded != &seg_hex {
                return invalid_result(
                    format!(
                        "回放段 #{} 内嵌校验和不匹配: expected={embedded}, computed={seg_hex}",
                        seg_idx + 1
                    ),
                    claimed_checksum,
                );
            }
        }

        total_rounds += rounds;
        total_ticks += ticks;

        let mut used_canonical = vec![false; tank_count];
        for (slot, &sc) in seg_scores.iter().enumerate() {
            let canonical =
                resolve_canonical_slot(seg, slot, &participants, &mut used_canonical);
            agg_scores[canonical] = agg_scores[canonical].saturating_add(sc);
        }

        combined_hash = fnv1a_update(combined_hash, &seg.seed.to_le_bytes());
        combined_hash = fnv1a_update(combined_hash, &seg_checksum.to_le_bytes());
        if let Some(ref map) = seg.seat_map {
            for &m in map {
                combined_hash = fnv1a_update(combined_hash, &[m as u8]);
            }
        }
    }

    let final_checksum = format!("{combined_hash:016x}");

    if let Some(claimed) = claimed_checksum {
        let norm = normalize_checksum(claimed);
        if norm != final_checksum {
            return VerifiedReplayResult {
                valid: false,
                reason: format!(
                    "校验和不匹配（疑似篡改）: claimed={norm}, computed={final_checksum}"
                ),
                tank_count,
                rounds: total_rounds,
                total_ticks,
                participants,
                teams,
                scores: agg_scores,
                final_checksum,
                claimed_checksum: Some(claimed.to_string()),
            };
        }
    }

    VerifiedReplayResult {
        valid: true,
        reason: "ok".to_string(),
        tank_count,
        rounds: total_rounds,
        total_ticks,
        participants,
        teams,
        scores: agg_scores,
        final_checksum,
        claimed_checksum: claimed_checksum.map(str::to_string),
    }
}
