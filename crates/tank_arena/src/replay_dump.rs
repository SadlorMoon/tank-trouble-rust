//! `tank_arena replay`：把一份 `.ttrep` 逐拍展开成 JSON Lines，供 bot 作者复盘。
//!
//! 每拍一行，给出这一拍开始时各座位按下的键、坦克概况、本拍说出的队聊、
//! 本拍生效的头顶想法，以及这一拍步进后发生的击毁。加 `--seat S` 时，再附上
//! 该座位在这一拍做决定时收到的观测（和竞技场发给子进程 bot 的 tick 消息同一构造）。
//! 只读：不改录像，不碰物理常量。

use std::io::Write;

use serde::Serialize;
use tank_core::replay::ReplayActionIndex;
use tank_core::{decode_input, Battle, Hit, ReplayActionKind, TankId, TankInput, TtrepReplay};

use crate::protocol::{build_tick_observation_with_team_msgs, weapon_to_str, TeamMessageObs, TickObservation};
use crate::runner::TankBrief;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DumpOptions {
    /// 附上该座位的完整观测；同时让 `before_death` 只看这个座位的阵亡。
    pub seat: Option<usize>,
    /// 包含的第一拍（录像内 0 起的帧序号）。
    pub from: Option<u32>,
    /// 包含的最后一拍。
    pub to: Option<u32>,
    /// 只输出每次阵亡前的这么多拍（含阵亡那一拍）。
    pub before_death: Option<u32>,
}

#[derive(Serialize)]
struct Header<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    seed: u64,
    tank_count: u8,
    names: &'a [String],
    total_ticks: u32,
    mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_mode: Option<String>,
    max_bullets: u8,
    keys_format: &'static str,
    /// The arena round this file holds, as the bot saw it in `round`.
    round: u32,
    /// False when the file did not say (one game, or an older multi-round file): then 1 is assumed.
    round_recorded: bool,
    deaths: Vec<DeathLine>,
}

#[derive(Clone, Serialize)]
struct DeathLine {
    i: u32,
    victim: TankId,
    killer: TankId,
    weapon: &'static str,
}

#[derive(Serialize)]
struct Said {
    slot: usize,
    text: String,
}

#[derive(Serialize)]
struct ThoughtLine {
    slot: usize,
    text: String,
}

#[derive(Serialize)]
struct TickLine {
    #[serde(rename = "type")]
    kind: &'static str,
    /// 录像内 0 起帧序号，`--from/--to` 用的就是它。
    i: u32,
    /// 这一拍开始时的对局拍号（与 bot 收到的 `tick` 相同）。
    tick: u64,
    keys: Vec<String>,
    tanks: Vec<TankBrief>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    say: Vec<Said>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    thought: Vec<ThoughtLine>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    deaths: Vec<DeathLine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    obs: Option<TickObservation>,
}

#[derive(Serialize)]
struct EndLine {
    #[serde(rename = "type")]
    kind: &'static str,
    ticks: u32,
    scores: Vec<u64>,
    alive: Vec<TankId>,
}

pub const KEYS_FORMAT: &str = "f b l r s：前 后 左 右 开火，没按的位置写 .";

pub fn keys_string(input: TankInput) -> String {
    let mut s = String::with_capacity(5);
    for (on, c) in [
        (input.forward, 'f'),
        (input.backward, 'b'),
        (input.left, 'l'),
        (input.right, 'r'),
        (input.fire, 's'),
    ] {
        s.push(if on { c } else { '.' });
    }
    s
}

fn kill_weapon(hit: Hit, battle: &Battle) -> &'static str {
    battle
        .last_events()
        .iter()
        .find_map(|ev| match *ev {
            tank_core::SimEvent::Kill { owner, victim, weapon } if owner == hit.owner && victim == hit.victim => {
                Some(weapon.as_sdk_str())
            }
            _ => None,
        })
        .unwrap_or("unknown")
}

fn tanks_brief(battle: &Battle) -> Vec<TankBrief> {
    battle
        .snapshot()
        .tanks()
        .iter()
        .map(|t| TankBrief {
            id: t.id,
            x: t.pose.position.x,
            y: t.pose.position.y,
            angle: t.pose.angle_deg,
            alive: t.alive,
            weapon: weapon_to_str(t.weapon).to_string(),
        })
        .collect()
}

/// 第一遍：只为找出阵亡拍（`--before-death` 和表头用）。
fn scan_deaths(replay: &TtrepReplay, index: &ReplayActionIndex) -> Result<Vec<DeathLine>, String> {
    let mut battle = replay.build_battle().map_err(|e| format!("cannot rebuild battle: {e}"))?;
    let (mut inputs, mut hits) = (Vec::new(), Vec::new());
    let mut out = Vec::new();
    for i in 0..replay.total_ticks {
        if !replay.step_indexed_tick(index, &mut battle, i, &mut inputs, &mut hits) {
            return Err(format!("replay stopped early at frame {i}"));
        }
        for &hit in &hits {
            out.push(DeathLine { i, victim: hit.victim, killer: hit.owner, weapon: kill_weapon(hit, &battle) });
        }
    }
    Ok(out)
}

fn wanted(i: u32, opts: &DumpOptions, deaths: &[DeathLine]) -> bool {
    if opts.from.is_some_and(|f| i < f) || opts.to.is_some_and(|t| i > t) {
        return false;
    }
    match opts.before_death {
        None => true,
        Some(window) => deaths
            .iter()
            .filter(|d| opts.seat.is_none_or(|s| d.victim == s))
            .any(|d| i <= d.i && d.i - i < window.max(1)),
    }
}

pub fn dump_replay(replay: &TtrepReplay, opts: &DumpOptions, out: &mut impl Write) -> Result<(), String> {
    let count = usize::from(replay.tank_count);
    if let Some(s) = opts.seat {
        if s >= count {
            return Err(format!("--seat {s} is out of range (this replay has {count} seats)"));
        }
    }
    // One action index for both passes, so a frame looks up only its own actions.
    let index = ReplayActionIndex::new(replay);
    let deaths = scan_deaths(replay, &index)?;
    let mut battle = replay.build_battle().map_err(|e| format!("cannot rebuild battle: {e}"))?;
    let max_bullets = usize::from(replay.max_bullets);
    let round = u64::from(replay.round.unwrap_or(1));

    // Sparse lists sorted by frame (stable, so same-frame order is kept), not one
    // bucket per frame: a long replay with few messages costs only its messages.
    let mut said: Vec<(u32, usize, &str)> = Vec::new();
    let mut thoughts: Vec<(u32, usize, &str)> = Vec::new();
    for action in &replay.tick_actions {
        match &action.kind {
            ReplayActionKind::TeamSay { slot, text } if action.tick <= replay.total_ticks => {
                said.push((action.tick, usize::from(*slot), text))
            }
            ReplayActionKind::Display(tank_core::DisplayEvent::Thought { slot, text, .. })
                if action.tick <= replay.total_ticks + 1 =>
            {
                thoughts.push((action.tick, usize::from(*slot), text))
            }
            _ => {}
        }
    }
    said.sort_by_key(|e| e.0);
    thoughts.sort_by_key(|e| e.0);
    let said_at = |tick: u32| events_at(&said, tick);
    let thought_at = |tick: u32| events_at(&thoughts, tick);

    let header = Header {
        kind: "header",
        seed: replay.seed,
        tank_count: replay.tank_count,
        names: &replay.names,
        total_ticks: replay.total_ticks,
        mode: battle.mode().name().into(),
        item_mode: battle.mode().item_mode().map(str::to_owned),
        max_bullets: replay.max_bullets,
        keys_format: KEYS_FORMAT,
        round: replay.round.unwrap_or(1),
        round_recorded: replay.round.is_some(),
        deaths: deaths.clone(),
    };
    write_line(out, &header)?;

    let (mut inputs, mut hits) = (Vec::new(), Vec::new());
    // 第 i 拍说的话在第 i+1 拍才送到队友手里，和竞技场一致。
    let mut pending: Vec<(Option<u8>, TeamMessageObs)> = Vec::new();
    for i in 0..replay.total_ticks {
        let row = replay.tick_inputs(i).ok_or_else(|| format!("missing inputs for frame {i}"))?;
        let keys: Vec<String> = row[..count].iter().map(|&b| keys_string(decode_input(b))).collect();
        let snap = battle.snapshot();
        let tick = snap.tick();
        let show = wanted(i, opts, &deaths);
        let obs = match (show, opts.seat) {
            (true, Some(s)) => {
                let team = snap.team_of(s);
                let msgs = pending
                    .iter()
                    .filter(|(t, m)| team.is_some() && *t == team && m.from != s)
                    .map(|(_, m)| m.clone())
                    .collect();
                Some(build_tick_observation_with_team_msgs(&battle, &snap, s, Some(round), max_bullets, msgs))
            }
            _ => None,
        };
        let tanks = if show { tanks_brief(&battle) } else { Vec::new() };
        pending = said_at(i)
            .iter()
            .map(|&(_, slot, text)| (snap.team_of(slot), TeamMessageObs { from: slot, tick, text: text.to_owned() }))
            .collect();

        if !replay.step_indexed_tick(&index, &mut battle, i, &mut inputs, &mut hits) {
            return Err(format!("replay stopped early at frame {i}"));
        }
        if show {
            let line = TickLine {
                kind: "tick",
                i,
                tick,
                keys,
                tanks,
                say: said_at(i).iter().map(|&(_, slot, text)| Said { slot, text: text.to_owned() }).collect(),
                thought: thought_at(i + 1)
                    .iter()
                    .map(|&(_, slot, text)| ThoughtLine { slot, text: text.to_owned() })
                    .collect(),
                deaths: deaths.iter().filter(|d| d.i == i).cloned().collect(),
                obs,
            };
            write_line(out, &line)?;
        }
    }

    let end_snap = battle.snapshot();
    let end = EndLine {
        kind: "end",
        ticks: replay.total_ticks,
        scores: end_snap.tanks().iter().map(|t| t.score).collect(),
        alive: end_snap.tanks().iter().filter(|t| t.alive).map(|t| t.id).collect(),
    };
    write_line(out, &end)
}

fn events_at<'a>(events: &'a [(u32, usize, &'a str)], tick: u32) -> &'a [(u32, usize, &'a str)] {
    let start = events.partition_point(|e| e.0 < tick);
    let end = start + events[start..].partition_point(|e| e.0 == tick);
    &events[start..end]
}

/// Returned when the reader closed the pipe early (for example `| head`); not a failure.
pub const OUTPUT_CLOSED: &str = "output closed";

fn write_line(out: &mut impl Write, value: &impl Serialize) -> Result<(), String> {
    let io = |e: std::io::Error| {
        if e.kind() == std::io::ErrorKind::BrokenPipe { OUTPUT_CLOSED.to_string() } else { format!("write failed: {e}") }
    };
    serde_json::to_writer(&mut *out, value).map_err(|e| match e.io_error_kind() {
        Some(std::io::ErrorKind::BrokenPipe) => OUTPUT_CLOSED.to_string(),
        _ => format!("json write failed: {e}"),
    })?;
    out.write_all(b"\n").map_err(io)
}
