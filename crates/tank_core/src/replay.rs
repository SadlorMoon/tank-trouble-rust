//! 纯净 4399 v4.0 确定性输入位掩码与 `.ttrep` v1 二进制回放编解码器（零外部依赖，兼容 Native 与 wasm32）。

use std::fmt;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use crate::battle::{Battle, BattleError, Hit};
use crate::config::{BattleOptions, BattleSettings, CrateSettings, MazeOptions, MAX_TANKS};
use crate::equipment::EquipmentKind;
use crate::math::Point;
use crate::tank::TankInput;
use crate::weapon::WeaponKind;

const BIT_FORWARD: u8 = 1 << 0;
const BIT_BACKWARD: u8 = 1 << 1;
const BIT_LEFT: u8 = 1 << 2;
const BIT_RIGHT: u8 = 1 << 3;
const BIT_FIRE: u8 = 1 << 4;

/// 将 5 键输入压缩为低 5 位掩码。
#[inline]
pub const fn encode_input(input: TankInput) -> u8 {
    let mut mask = 0u8;
    if input.forward {
        mask |= BIT_FORWARD;
    }
    if input.backward {
        mask |= BIT_BACKWARD;
    }
    if input.left {
        mask |= BIT_LEFT;
    }
    if input.right {
        mask |= BIT_RIGHT;
    }
    if input.fire {
        mask |= BIT_FIRE;
    }
    mask
}

/// 从低 5 位掩码还原输入，高位自动忽略。
#[inline]
pub const fn decode_input(mask: u8) -> TankInput {
    TankInput {
        forward: mask & BIT_FORWARD != 0,
        backward: mask & BIT_BACKWARD != 0,
        left: mask & BIT_LEFT != 0,
        right: mask & BIT_RIGHT != 0,
        fire: mask & BIT_FIRE != 0,
    }
}

pub const TTREP_MAGIC: [u8; 4] = *b"TTRP";
pub const TTREP_VERSION: u8 = 1;
pub const TTREP_VERSION_V2: u8 = 2;
pub const MAX_TEAM_MSG_CHARS: usize = 64;
pub const MAX_TEAM_MSG_BYTES: usize = 256;
pub const TEAM_MSG_COOLDOWN_TICKS: u64 = 5;
const MAX_NAME_BYTES: usize = 128;
const MAX_REPLAY_TICKS: u32 = 1_000_000;
const MAX_INITIAL_STATE_BYTES: usize = 256 * 1024;
const MAX_TICK_ACTIONS: usize = 200_000;

/// 规范化队内短消息：替换控制字符与换行为空格并首尾裁剪；按字符数 `<= 64` 与 UTF-8 字节数 `<= 256` 截断。
pub fn sanitize_team_msg(raw: &str) -> Option<String> {
    let trimmed_raw = raw.trim_matches(|c: char| c.is_control() || c.is_whitespace());
    if trimmed_raw.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(trimmed_raw.len().min(MAX_TEAM_MSG_BYTES));
    for raw_ch in trimmed_raw.chars().take(MAX_TEAM_MSG_CHARS) {
        let ch = if raw_ch.is_control() { ' ' } else { raw_ch };
        if out.len() + ch.len_utf8() > MAX_TEAM_MSG_BYTES {
            break;
        }
        out.push(ch);
    }
    let end_len = out.trim_end().len();
    out.truncate(end_len);
    (!out.is_empty()).then_some(out)
}

/// 非 5 键的确定性每帧附加动作（用于 `.ttrep` v2 100% 比特精确还原鼠标瞄准、乱斗额外刷箱、沙盒测试与队内通信记录）。
#[derive(Clone, Debug, PartialEq)]
pub enum ReplayActionKind {
    /// 清除槽位的经典鼠标与遥控瞄准（mode 0）
    ClearAim { slot: u8 },
    /// 经典鼠标瞄准 + 遥控导弹瞄准（mode 1）
    MouseAim { slot: u8, x: f32, y: f32 },
    /// 仅遥控导弹瞄准（mode 2）
    RemoteAim { slot: u8, x: f32, y: f32 },
    /// 步进前手动刷箱（沙盒 C 键 / 按钮）
    SpawnCrate,
    /// 步进前切换武器（沙盒测试）
    SetWeapon { slot: u8, weapon_id: u8 },
    /// 步进前切换装备（沙盒测试）
    SetEquipment { slot: u8, equip_id: u8 },
    /// 步进后乱斗额外刷箱（对应 `brawl_mode` 每 50 tick 额外刷箱）
    BrawlSpawnCrate,
    /// Actual local brawl switch. Large fixed-maze / 4+ games retain spread spawns when off.
    /// Extra crate attempts are separate explicit post-step events.
    SetBrawlMode(bool),
    QueueMode { mode: crate::MatchMode, seed: u64 },
    /// Already run on arrival at this boundary; unlike legacy tag 3 this can occur at T.
    BoundaryCrate,
    /// Exact equipment call. Legacy tag 5 also forced a loadout reset.
    ApplyEquipment { slot: u8, equip_id: u8 },
    /// 队内自由文本消息记录（仅元数据，不影响物理步进与 RNG）
    TeamSay { slot: u8, text: String },
    Display(crate::DisplayEvent),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayTickAction {
    pub tick: u32,
    pub kind: ReplayActionKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TtrepError {
    Truncated,
    InvalidMagic,
    UnsupportedVersion(u8),
    InvalidTankCount(u8),
    InvalidFlag(&'static str, u8),
    InvalidFloat(&'static str),
    InvalidUtf8,
    LimitExceeded(&'static str),
    TrailingBytes(usize),
    Io(String),
}

impl fmt::Display for TtrepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "ttrep data truncated"),
            Self::InvalidMagic => write!(f, "invalid ttrep magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported ttrep version: {v}"),
            Self::InvalidTankCount(n) => write!(f, "invalid ttrep tank count: {n}"),
            Self::InvalidFlag(name, v) => write!(f, "invalid boolean flag for {name}: {v}"),
            Self::InvalidFloat(name) => write!(f, "non-finite float for {name}"),
            Self::InvalidUtf8 => write!(f, "invalid utf-8 in ttrep name"),
            Self::LimitExceeded(ctx) => write!(f, "ttrep limit exceeded: {ctx}"),
            Self::TrailingBytes(n) => write!(f, "ttrep has {n} trailing bytes"),
            Self::Io(msg) => write!(f, "ttrep io error: {msg}"),
        }
    }
}

impl std::error::Error for TtrepError {}

/// Largest single portrait kept in a replay.
pub const MAX_REPLAY_PORTRAIT_BYTES: usize = 64 * 1024;
const PORTRAIT_SECTION_MAGIC: [u8; 4] = *b"PORT";
/// Which round of a multi-round arena match a file holds (`ROND` + u32), v2 only.
const ROUND_SECTION_MAGIC: [u8; 4] = *b"ROND";


#[derive(Clone, Debug, PartialEq)]
pub struct TtrepReplay {
    pub seed: u64,
    pub tank_count: u8,
    pub fixed_maze: Option<MazeOptions>,
    pub max_bullets: u8,
    pub use_smooth_collision: bool,
    pub crate_max: u8,
    pub crate_interval_mult: f64,
    pub names: Vec<String>,
    pub total_ticks: u32,
    /// Packed 5-bit input bytes, length == `total_ticks * tank_count`.
    pub inputs: Vec<u8>,
    /// Optional authoritative `TTST` battle state captured at tick 0 of this round (`.ttrep` v2).
    /// When present, replay reconstruction is 100% bit-exact for any round number, 2v2, large maze, or custom teams.
    pub initial_state: Option<Vec<u8>>,
    /// Sparse per-tick non-keyboard actions (mouse aim, brawl extra crates, sandbox actions) in `.ttrep` v2.
    pub tick_actions: Vec<ReplayTickAction>,
    /// Side-card pictures by seat, as the players set them (still or animated file bytes,
    /// never decoded here). Stored after the actions as a `PORT` section, v2 only.
    pub portraits: Vec<(u8, Vec<u8>)>,
    /// The round of a multi-round arena match this file holds, counted from 1. `None` in
    /// files that never said: a single game, or arena files from before this was recorded.
    /// Stored after the pictures as a `ROND` section, v2 only; files without it are unchanged.
    pub round: Option<u32>,
}

/// Stable counting index. Construction is O(T+A), lookup is O(1), even for old
/// hand-authored v2 streams with out-of-order actions; entry order within a tick is preserved.
pub struct ReplayActionIndex {
    offsets: Vec<u32>,
    order: Vec<u32>,
}

impl ReplayActionIndex {
    pub fn new(replay: &TtrepReplay) -> Self {
        // Frames are [0, T), but a menu toggle is already applied on the reached
        // boundary [0, T]. Old unexecuted pre-step actions at T must stay unexecuted.
        let in_range = |a: &ReplayTickAction| a.tick < replay.total_ticks
            || (a.tick == replay.total_ticks && matches!(a.kind, ReplayActionKind::SetBrawlMode(_) | ReplayActionKind::QueueMode { .. } | ReplayActionKind::BoundaryCrate));
        let mut offsets = vec![0u32; replay.total_ticks as usize + 2];
        for a in &replay.tick_actions {
            if in_range(a) { offsets[a.tick as usize + 1] += 1; }
        }
        for i in 1..offsets.len() { offsets[i] += offsets[i-1]; }
        let mut cursor = offsets.clone();
        let mut order = vec![0u32; *offsets.last().unwrap_or(&0) as usize];
        for (i, a) in replay.tick_actions.iter().enumerate() {
            if in_range(a) {
                let pos = &mut cursor[a.tick as usize];
                order[*pos as usize] = i as u32;
                *pos += 1;
            }
        }
        Self { offsets, order }
    }

    pub fn at<'a>(&'a self, replay: &'a TtrepReplay, tick: u32) -> impl Iterator<Item=&'a ReplayTickAction> + Clone {
        let range = self.offsets.get(tick as usize..).and_then(|x| x.get(..2))
            .map_or(0..0, |x| x[0] as usize..x[1] as usize);
        self.order[range].iter().map(|i| &replay.tick_actions[*i as usize])
    }
}

impl TtrepReplay {
    pub fn battle_options(&self) -> BattleOptions {
        BattleSettings {
            max_bullets: usize::from(self.max_bullets.min(10)),
            use_smooth_collision: self.use_smooth_collision,
        }
        .with_crates(CrateSettings::new(
            usize::from(self.crate_max.min(10)),
            self.crate_interval_mult,
        ))
    }

    pub fn build_battle(&self) -> Result<Battle, BattleError> {
        let mut battle = if let Some(state_bytes) = &self.initial_state {
            Battle::from_state_bytes(state_bytes)
                .map_err(|_| BattleError::InvalidTankCount { count: 0 })?
        } else {
            Battle::new_random_round_with_options(
                usize::from(self.tank_count), self.battle_options(), self.fixed_maze, self.seed,
            )?
        };
        self.apply_reached_boundary(&mut battle, self.tick_actions.iter().filter(|a| a.tick == 0));
        Ok(battle)
    }

    // A frame advances from boundary N to N+1. Tag 8 records a live menu switch,
    // not a planned simulation input: its final value is visible on arrival, including
    // when the recorder seals before there is another input row. It consumes no tick/RNG.
    fn apply_reached_boundary<'a>(&self, battle: &mut Battle, actions: impl Iterator<Item = &'a ReplayTickAction>) {
        for a in actions {
            match a.kind {
                ReplayActionKind::QueueMode { mode, seed } => battle.queue_mode(mode,seed),
                ReplayActionKind::SetBrawlMode(on) => {
                    battle.set_spread_spawns(on || self.fixed_maze.is_some() || self.tank_count >= 4);
                }
                ReplayActionKind::BoundaryCrate => { let _ = battle.debug_spawn_crate(); }
                _ => {}
            }
        }
    }

    /// 将 `tick_index` 步进前需要生效的附加动作（鼠标瞄准、沙盒调试等）应用到 `battle`。
    pub fn apply_pre_step_actions(&self, battle: &mut Battle, tick_index: u32) {
        let actions = self.tick_actions.iter().filter(|a| a.tick == tick_index);
        // build_battle / apply_post_step_actions already ran non-idempotent boundary calls.
        self.apply_reached_boundary(battle, actions.clone().filter(|a| matches!(a.kind, ReplayActionKind::SetBrawlMode(_))));
        if tick_index < self.total_ticks { self.apply_pre(battle, actions); }
    }

    fn apply_pre<'a>(&self, battle: &mut Battle, actions: impl Iterator<Item = &'a ReplayTickAction>) {
        for act in actions {
            match &act.kind {
                ReplayActionKind::ClearAim { slot } => {
                    let s = usize::from(*slot);
                    battle.set_mouse_aim(s, None);
                    battle.set_remote_aim(s, None);
                }
                ReplayActionKind::MouseAim { slot, x, y } => {
                    let s = usize::from(*slot);
                    let p = Point::new(f64::from(*x), f64::from(*y));
                    battle.set_mouse_aim(s, Some(p));
                    battle.set_remote_aim(s, Some(p));
                }
                ReplayActionKind::RemoteAim { slot, x, y } => {
                    let s = usize::from(*slot);
                    let p = Point::new(f64::from(*x), f64::from(*y));
                    battle.set_mouse_aim(s, None);
                    battle.set_remote_aim(s, Some(p));
                }
                // Tag 8 was already applied on arrival at this boundary.
                ReplayActionKind::SetBrawlMode(_) | ReplayActionKind::QueueMode { .. } | ReplayActionKind::BoundaryCrate => {}
                ReplayActionKind::SpawnCrate => {
                    let _ = battle.debug_spawn_crate();
                }
                ReplayActionKind::SetWeapon { slot, weapon_id } => {
                    if let Some(w) = weapon_from_id(*weapon_id) {
                        let _ = battle.debug_set_weapon(usize::from(*slot), w);
                    }
                }
                ReplayActionKind::SetEquipment { slot, equip_id } |
                ReplayActionKind::ApplyEquipment { slot, equip_id } => {
                    let s = usize::from(*slot);
                    let eq = match *equip_id {
                        0 => None,
                        1 => Some(EquipmentKind::Shield),
                        2 => Some(EquipmentKind::ElToro),
                        _ => continue,
                    };
                    if matches!(act.kind, ReplayActionKind::ApplyEquipment { .. }) {
                        let _ = battle.set_equipment(s, eq);
                        continue;
                    }
                    if eq == Some(EquipmentKind::ElToro) {
                        let _ = battle.debug_set_weapon(s, WeaponKind::Bullet);
                    }
                    if eq.is_some() {
                        let _ = battle.set_equipment(s, None);
                    }
                    let _ = battle.set_equipment(s, eq);
                }
                ReplayActionKind::BrawlSpawnCrate | ReplayActionKind::Display(_) | ReplayActionKind::TeamSay { .. } => {}
            }
        }
    }

    /// 将 `tick_index` 步进后需要生效的附加动作（乱斗定时刷箱）应用到 `battle`。
    pub fn apply_post_step_actions(&self, battle: &mut Battle, tick_index: u32) {
        if tick_index < self.total_ticks {
            Self::apply_post(battle, self.tick_actions.iter().filter(|a| a.tick == tick_index));
            self.apply_reached_boundary(battle, self.tick_actions.iter().filter(|a| a.tick == tick_index + 1));
        }
    }

    fn apply_post<'a>(battle: &mut Battle, actions: impl Iterator<Item = &'a ReplayTickAction>) {
        for act in actions {
            match &act.kind {
                ReplayActionKind::BrawlSpawnCrate => {
                    let _ = battle.debug_spawn_crate();
                }
                ReplayActionKind::TeamSay { .. } => {}
                _ => {}
            }
        }
    }

    /// 使用录像局内相对拍号查询展示快照；不得并入物理步进。
    pub fn display_at(&self,tick:u32)->crate::DisplayBoard {
        let mut board=crate::DisplayBoard::default();
        for action in &self.tick_actions {
            if action.tick<=tick.min(self.total_ticks) {
                if let ReplayActionKind::Display(update)=&action.kind {board.apply(u64::from(action.tick),update);}
            }
        }
        board
    }

    pub fn team_messages(&self) -> Vec<(u32, u8, &str)> {
        self.tick_actions
            .iter()
            .filter_map(|act| match &act.kind {
                ReplayActionKind::TeamSay { slot, text } => Some((act.tick, *slot, text.as_str())),
                _ => None,
            })
            .collect()
    }

    /// 完整推进回放的第 `tick_index` 帧（前动作 -> `step_into` -> 后动作）。
    pub fn step_replay_tick(
        &self,
        battle: &mut Battle,
        tick_index: u32,
        inputs_buf: &mut Vec<TankInput>,
        hits_buf: &mut Vec<Hit>,
    ) -> bool {
        let advanced = self.step_with_actions(battle, tick_index, inputs_buf, hits_buf,
            self.tick_actions.iter().filter(|a| a.tick == tick_index));
        if advanced {
            self.apply_reached_boundary(battle, self.tick_actions.iter().filter(|a| a.tick == tick_index + 1));
        }
        advanced
    }

    pub fn step_indexed_tick(&self, index: &ReplayActionIndex, battle: &mut Battle, tick_index: u32,
        inputs_buf: &mut Vec<TankInput>, hits_buf: &mut Vec<Hit>) -> bool {
        let advanced = self.step_with_actions(battle, tick_index, inputs_buf, hits_buf, index.at(self, tick_index));
        if advanced { self.apply_reached_boundary(battle, index.at(self, tick_index + 1)); }
        advanced
    }

    fn step_with_actions<'a>(&self, battle: &mut Battle, tick_index: u32, inputs_buf: &mut Vec<TankInput>,
        hits_buf: &mut Vec<Hit>, actions: impl Iterator<Item = &'a ReplayTickAction> + Clone) -> bool {
        let Some(row) = self.tick_inputs(tick_index) else {
            return false;
        };
        let count = usize::from(self.tank_count);
        self.apply_pre(battle, actions.clone());
        inputs_buf.clear();
        for &b in &row[..count] {
            inputs_buf.push(decode_input(b));
        }
        if battle.step_into(inputs_buf, hits_buf).is_err() {
            return false;
        }
        Self::apply_post(battle, actions);
        true
    }

    pub fn tick_inputs(&self, tick_index: u32) -> Option<&[u8]> {
        let count = usize::from(self.tank_count);
        let start = (tick_index as usize).checked_mul(count)?;
        let end = start.checked_add(count)?;
        self.inputs.get(start..end)
    }

    pub fn encode(&self) -> Result<Vec<u8>, TtrepError> {
        if !(2..=MAX_TANKS as u8).contains(&self.tank_count) {
            return Err(TtrepError::InvalidTankCount(self.tank_count));
        }
        if !self.crate_interval_mult.is_finite() || self.crate_interval_mult <= 0.0 {
            return Err(TtrepError::InvalidFloat("crate_interval_mult"));
        }
        let expected_inputs = (self.total_ticks as usize)
            .checked_mul(usize::from(self.tank_count))
            .ok_or(TtrepError::LimitExceeded("inputs"))?;
        if self.inputs.len() != expected_inputs {
            return Err(TtrepError::LimitExceeded("inputs_length_mismatch"));
        }

        let is_v2 = self.initial_state.is_some()
            || !self.tick_actions.is_empty()
            || !self.portraits.is_empty()
            || self.round.is_some();
        if self.round == Some(0) {
            return Err(TtrepError::LimitExceeded("round"));
        }
        let mut seen = [false; MAX_TANKS];
        for (slot, bytes) in &self.portraits {
            let i = usize::from(*slot);
            if i >= usize::from(self.tank_count) || seen[i] || bytes.is_empty() || bytes.len() > MAX_REPLAY_PORTRAIT_BYTES {
                return Err(TtrepError::LimitExceeded("portraits"));
            }
            seen[i] = true;
        }
        if let Some(st) = &self.initial_state {
            if st.len() > MAX_INITIAL_STATE_BYTES {
                return Err(TtrepError::LimitExceeded("initial_state"));
            }
        }
        if self.tick_actions.len() > MAX_TICK_ACTIONS {
            return Err(TtrepError::LimitExceeded("tick_actions"));
        }

        let extra_cap = self.initial_state.as_ref().map_or(0, Vec::len) + self.tick_actions.len() * 14;
        let mut buf = Vec::with_capacity(64 + self.inputs.len() + extra_cap);
        buf.extend_from_slice(&TTREP_MAGIC);
        buf.push(if is_v2 { TTREP_VERSION_V2 } else { TTREP_VERSION });
        buf.extend_from_slice(&self.seed.to_le_bytes());
        buf.push(self.tank_count);
        match self.fixed_maze {
            Some(m) => {
                if !MazeOptions::supported_size(m.width, m.height) { return Err(TtrepError::LimitExceeded("maze dimensions")); }
                buf.push(1);
                buf.extend_from_slice(&m.width.to_le_bytes());
                buf.extend_from_slice(&m.height.to_le_bytes());
                buf.push(u8::from(m.open_dead_ends));
            }
            None => buf.push(0),
        }
        buf.push(self.max_bullets);
        buf.push(u8::from(self.use_smooth_collision));
        buf.push(self.crate_max);
        buf.extend_from_slice(&self.crate_interval_mult.to_le_bytes());
        for idx in 0..usize::from(self.tank_count) {
            let fallback;
            let name = match self.names.get(idx) {
                Some(n) => n.as_str(),
                None => {
                    fallback = format!("P{}", idx + 1);
                    fallback.as_str()
                }
            };
            let truncated = truncate_utf8_bytes(name, MAX_NAME_BYTES);
            let raw = truncated.as_bytes();
            buf.extend_from_slice(&(raw.len() as u16).to_le_bytes());
            buf.extend_from_slice(raw);
        }
        buf.extend_from_slice(&self.total_ticks.to_le_bytes());
        for &b in &self.inputs {
            buf.push(b & 0x1F);
        }
        if is_v2 {
            match &self.initial_state {
                Some(st) => {
                    buf.extend_from_slice(&(st.len() as u32).to_le_bytes());
                    buf.extend_from_slice(st);
                }
                None => buf.extend_from_slice(&0u32.to_le_bytes()),
            }
            buf.extend_from_slice(&(self.tick_actions.len() as u32).to_le_bytes());
            for act in &self.tick_actions {
                buf.extend_from_slice(&act.tick.to_le_bytes());
                match &act.kind {
                    ReplayActionKind::ClearAim { slot } => {
                        buf.push(0);
                        buf.push(*slot);
                    }
                    ReplayActionKind::MouseAim { slot, x, y } => {
                        buf.push(1);
                        buf.push(*slot);
                        buf.extend_from_slice(&x.to_le_bytes());
                        buf.extend_from_slice(&y.to_le_bytes());
                    }
                    ReplayActionKind::RemoteAim { slot, x, y } => {
                        buf.push(2);
                        buf.push(*slot);
                        buf.extend_from_slice(&x.to_le_bytes());
                        buf.extend_from_slice(&y.to_le_bytes());
                    }
                    ReplayActionKind::SpawnCrate => {
                        buf.push(3);
                    }
                    ReplayActionKind::SetWeapon { slot, weapon_id } => {
                        buf.push(4);
                        buf.push(*slot);
                        buf.push(*weapon_id);
                    }
                    ReplayActionKind::SetEquipment { slot, equip_id } => {
                        buf.push(5);
                        buf.push(*slot);
                        buf.push(*equip_id);
                    }
                    ReplayActionKind::BoundaryCrate => buf.push(9),
                    ReplayActionKind::ApplyEquipment { slot, equip_id } => buf.extend_from_slice(&[10, *slot, *equip_id]),
                    ReplayActionKind::QueueMode { mode, seed } => {
                        buf.extend_from_slice(&[11, *mode as u8]); buf.extend_from_slice(&seed.to_le_bytes());
                    }
                    ReplayActionKind::SetBrawlMode(enabled) => buf.extend_from_slice(&[8, u8::from(*enabled)]),
                    ReplayActionKind::BrawlSpawnCrate => {
                        buf.push(6);
                    }
                    ReplayActionKind::Display(update)=>{
                        buf.push(12);
                        let mut data=Vec::with_capacity(update.encoded_len());
                        update.encode(&mut data);
                        buf.extend_from_slice(&(data.len() as u16).to_le_bytes());
                        buf.extend_from_slice(&data);
                    }
                    ReplayActionKind::TeamSay { slot, text } => {
                        let truncated = truncate_utf8_bytes(text, MAX_TEAM_MSG_BYTES);
                        let raw = truncated.as_bytes();
                        buf.push(7);
                        buf.push(*slot);
                        buf.extend_from_slice(&(raw.len() as u16).to_le_bytes());
                        buf.extend_from_slice(raw);
                    }
                }
            }
            if !self.portraits.is_empty() {
                buf.extend_from_slice(&PORTRAIT_SECTION_MAGIC);
                buf.push(self.portraits.len() as u8);
                for (slot, bytes) in &self.portraits {
                    buf.push(*slot);
                    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                    buf.extend_from_slice(bytes);
                }
            }
            if let Some(round) = self.round {
                buf.extend_from_slice(&ROUND_SECTION_MAGIC);
                buf.extend_from_slice(&round.to_le_bytes());
            }
        }
        Ok(buf)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, TtrepError> {
        let mut r = Reader::new(bytes);
        let magic = r.exact::<4>()?;
        if magic != TTREP_MAGIC {
            return Err(TtrepError::InvalidMagic);
        }
        let version = r.u8()?;
        if version != TTREP_VERSION && version != TTREP_VERSION_V2 {
            return Err(TtrepError::UnsupportedVersion(version));
        }
        let seed = r.u64()?;
        let tank_count = r.u8()?;
        if !(2..=MAX_TANKS as u8).contains(&tank_count) {
            return Err(TtrepError::InvalidTankCount(tank_count));
        }
        let has_fixed_maze = r.bool("has_fixed_maze")?;
        let fixed_maze = if has_fixed_maze {
            let width = r.u32()?;
            let height = r.u32()?;
            if !MazeOptions::supported_size(width, height) { return Err(TtrepError::LimitExceeded("maze dimensions")); }
            let open_dead_ends = r.bool("open_dead_ends")?;
            Some(MazeOptions {
                width,
                height,
                open_dead_ends,
            })
        } else {
            None
        };
        let max_bullets = r.u8()?;
        let use_smooth_collision = r.bool("use_smooth_collision")?;
        let crate_max = r.u8()?;
        let crate_interval_mult = r.f64("crate_interval_mult")?;
        if crate_interval_mult <= 0.0 {
            return Err(TtrepError::InvalidFloat("crate_interval_mult"));
        }
        let mut names = Vec::with_capacity(usize::from(tank_count));
        for _ in 0..tank_count {
            let len = usize::from(r.u16()?);
            if len > MAX_NAME_BYTES {
                return Err(TtrepError::LimitExceeded("name"));
            }
            let raw = r.slice(len)?;
            let name = std::str::from_utf8(raw)
                .map_err(|_| TtrepError::InvalidUtf8)?
                .to_string();
            names.push(name);
        }
        let total_ticks = r.u32()?;
        if total_ticks > MAX_REPLAY_TICKS {
            return Err(TtrepError::LimitExceeded("total_ticks"));
        }
        let input_len = (total_ticks as usize)
            .checked_mul(usize::from(tank_count))
            .ok_or(TtrepError::LimitExceeded("inputs"))?;
        let inputs: Vec<u8> = r.slice(input_len)?.iter().map(|&b| b & 0x1F).collect();
        let (initial_state, tick_actions) = if version == TTREP_VERSION_V2 {
            let state_len = r.u32()? as usize;
            if state_len > MAX_INITIAL_STATE_BYTES {
                return Err(TtrepError::LimitExceeded("initial_state"));
            }
            let initial_state = if state_len > 0 {
                Some(r.slice(state_len)?.to_vec())
            } else {
                None
            };
            let act_len = r.u32()? as usize;
            if act_len > MAX_TICK_ACTIONS {
                return Err(TtrepError::LimitExceeded("tick_actions"));
            }
            let mut tick_actions = Vec::with_capacity(act_len);
            for _ in 0..act_len {
                let tick = r.u32()?;
                let tag = r.u8()?;
                let kind = match tag {
                    0 => ReplayActionKind::ClearAim { slot: r.u8()? },
                    1 => ReplayActionKind::MouseAim {
                        slot: r.u8()?,
                        x: r.f32("mouse_x")?,
                        y: r.f32("mouse_y")?,
                    },
                    2 => ReplayActionKind::RemoteAim {
                        slot: r.u8()?,
                        x: r.f32("remote_x")?,
                        y: r.f32("remote_y")?,
                    },
                    3 => ReplayActionKind::SpawnCrate,
                    4 => ReplayActionKind::SetWeapon {
                        slot: r.u8()?,
                        weapon_id: r.u8()?,
                    },
                    5 => ReplayActionKind::SetEquipment {
                        slot: r.u8()?,
                        equip_id: r.u8()?,
                    },
                    6 => ReplayActionKind::BrawlSpawnCrate,
                    12 => {
                        let n=usize::from(r.u16()?);
                        if n>6+16*crate::display::PROFILE_CHARS {return Err(TtrepError::LimitExceeded("display event"));}
                        let mut raw=r.slice(n)?;
                        let update=crate::DisplayEvent::decode(&mut raw).ok_or(TtrepError::InvalidFlag("display event",12))?;
                        if !raw.is_empty() || update.slot()>=usize::from(tank_count){return Err(TtrepError::LimitExceeded("display slot"));}
                        ReplayActionKind::Display(update)
                    }
                    11 => {
                        let code=r.u8()?;
                        ReplayActionKind::QueueMode {mode:crate::MatchMode::decode(code).map_err(|_|TtrepError::InvalidFlag("mode",code))?, seed:r.u64()?}
                    }
                    8 => ReplayActionKind::SetBrawlMode(r.bool("brawl_mode")?),
                    9 => ReplayActionKind::BoundaryCrate,
                    10 => ReplayActionKind::ApplyEquipment { slot: r.u8()?, equip_id: r.u8()? },
                    7 => {
                        let slot = r.u8()?;
                        let len = usize::from(r.u16()?);
                        if len > MAX_TEAM_MSG_BYTES {
                            return Err(TtrepError::LimitExceeded("team_say"));
                        }
                        let raw = r.slice(len)?;
                        let text = std::str::from_utf8(raw)
                            .map_err(|_| TtrepError::InvalidUtf8)?
                            .to_string();
                        ReplayActionKind::TeamSay { slot, text }
                    }
                    other => return Err(TtrepError::InvalidFlag("tick_action_tag", other)),
                };
                tick_actions.push(ReplayTickAction { tick, kind });
            }
            (initial_state, tick_actions)
        } else {
            (None, Vec::new())
        };
        let mut portraits = Vec::new();
        let mut round = None;
        let mut section = if version == TTREP_VERSION_V2 && r.remaining() > 0 { Some(r.exact::<4>()?) } else { None };
        if section == Some(PORTRAIT_SECTION_MAGIC) {
            let count = r.u8()?;
            if count == 0 || count > tank_count {
                return Err(TtrepError::LimitExceeded("portraits"));
            }
            let mut seen = [false; MAX_TANKS];
            for _ in 0..count {
                let slot = r.u8()?;
                let len = r.u32()? as usize;
                let i = usize::from(slot);
                if slot >= tank_count || seen[i] || len == 0 || len > MAX_REPLAY_PORTRAIT_BYTES {
                    return Err(TtrepError::LimitExceeded("portraits"));
                }
                seen[i] = true;
                portraits.push((slot, r.slice(len)?.to_vec()));
            }
            section = if r.remaining() > 0 { Some(r.exact::<4>()?) } else { None };
        }
        if section == Some(ROUND_SECTION_MAGIC) {
            let n = r.u32()?;
            if n == 0 {
                return Err(TtrepError::LimitExceeded("round"));
            }
            round = Some(n);
            section = None;
        }
        if section.is_some() {
            return Err(TtrepError::InvalidFlag("trailing section", 0));
        }
        if r.remaining() != 0 {
            return Err(TtrepError::TrailingBytes(r.remaining()));
        }
        Ok(Self {
            seed,
            tank_count,
            fixed_maze,
            max_bullets,
            use_smooth_collision,
            crate_max,
            crate_interval_mult,
            names,
            total_ticks,
            inputs,
            initial_state,
            tick_actions,
            portraits,
            round,
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<(), TtrepError> {
        let path = path.as_ref();
        let bytes = self.encode()?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| TtrepError::Io(e.to_string()))?;
            }
        }
        fs::write(path, bytes).map_err(|e| TtrepError::Io(e.to_string()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self, TtrepError> {
        let bytes = fs::read(path.as_ref()).map_err(|e| TtrepError::Io(e.to_string()))?;
        Self::decode(&bytes)
    }
}

fn weapon_from_id(id: u8) -> Option<WeaponKind> {
    match id {
        0 => Some(WeaponKind::Bullet),
        1 => Some(WeaponKind::Laser),
        2 => Some(WeaponKind::Frag),
        3 => Some(WeaponKind::Gatling),
        4 => Some(WeaponKind::Homing),
        5 => Some(WeaponKind::RcMissile),
        6 => Some(WeaponKind::DeathRay),
        7 => Some(WeaponKind::Mine),
        _ => None,
    }
}

/// 轻量级单局自动录制器：同时供 `tank_server` 与 `tank_wasm` 复用，确保每局 `.ttrep` v2 回放比特精确。
#[derive(Clone, Debug)]
pub struct RoundRecorder {
    seed: u64,
    tank_count: u8,
    fixed_maze: Option<MazeOptions>,
    max_bullets: u8,
    use_smooth_collision: bool,
    crate_max: u8,
    crate_interval_mult: f64,
    names: Vec<String>,
    initial_state: Vec<u8>,
    inputs: Vec<u8>,
    tick_actions: Vec<ReplayTickAction>,
    total_ticks: u32,
    round_number: u64,
    action_bytes: usize,
    overflow: bool,
    last_aim: [(u8, u32, u32); MAX_TANKS],
}

impl RoundRecorder {
    pub fn start(
        battle: &Battle,
        seed: u64,
        fixed_maze: Option<MazeOptions>,
        names: Vec<String>,
    ) -> Self {
        let settings = battle.settings();
        let crates = battle.crate_settings();
        Self {
            seed,
            tank_count: battle.tanks().len() as u8,
            fixed_maze,
            max_bullets: settings.bullet_limit().min(10) as u8,
            use_smooth_collision: settings.use_smooth_collision,
            crate_max: crates.max_crates().min(10) as u8,
            crate_interval_mult: crates.spawn_interval_multiplier(),
            names,
            initial_state: battle.to_state_bytes(),
            inputs: Vec::with_capacity(2048),
            tick_actions: Vec::new(),
            total_ticks: 0,
            round_number: battle.round_number(),
            action_bytes: 0,
            overflow: false,
            last_aim: std::array::from_fn(|i| battle.remote_aim(i).map_or((0, 0, 0), |p| (2, (p.x as f32).to_bits(), (p.y as f32).to_bits()))),
        }
    }

    /// Seal at a tick boundary well before the wire/storage caps (includes free text).
    pub fn needs_segment(&self) -> bool {
        self.total_ticks > 0 && (self.action_bytes + self.inputs.len() + self.initial_state.len() >= 1024 * 1024
            || self.tick_actions.len() >= MAX_TICK_ACTIONS - 64 || self.total_ticks >= MAX_REPLAY_TICKS - 1)
    }
    pub fn overflowed(&self) -> bool { self.overflow }
    fn append_action(&mut self, action: ReplayTickAction) {
        if self.overflow || self.tick_actions.len() >= MAX_TICK_ACTIONS {
            self.overflow = true;
            return;
        }
        self.action_bytes += match &action.kind { ReplayActionKind::Display(x)=>16+x.encoded_len(), ReplayActionKind::TeamSay {text,..} => 16 + text.len(), _ => 16 };
        self.tick_actions.push(action);
    }

    pub fn round_number(&self) -> u64 {
        self.round_number
    }

    pub fn total_ticks(&self) -> u32 {
        self.total_ticks
    }

    /// 增量记录某槽位的鼠标/遥控瞄准变化（仅在 mode 或坐标实际变化时写入，保持体积极小）。
    pub fn record_mouse_aim(&mut self, slot: usize, mode: u8, x: f32, y: f32) {
        if slot >= usize::from(self.tank_count) || slot >= MAX_TANKS {
            return;
        }
        let norm_mode = if (mode == 1 || mode == 2) && x.is_finite() && y.is_finite() {
            mode
        } else {
            0
        };
        let key = if norm_mode == 0 {
            (0, 0, 0)
        } else {
            (norm_mode, x.to_bits(), y.to_bits())
        };
        if self.last_aim[slot] == key {
            return;
        }
        self.last_aim[slot] = key;
        let kind = match norm_mode {
            1 => ReplayActionKind::MouseAim {
                slot: slot as u8,
                x,
                y,
            },
            2 => ReplayActionKind::RemoteAim {
                slot: slot as u8,
                x,
                y,
            },
            _ => ReplayActionKind::ClearAim { slot: slot as u8 },
        };
        self.append_action(ReplayTickAction {
            tick: self.total_ticks,
            kind,
        });
    }

    /// A change at a completed frame boundary (or the beginning of a segment).
    pub fn record_display(&mut self,update:&crate::DisplayEvent) {
        if update.slot()<usize::from(self.tank_count) {
            self.append_action(ReplayTickAction{tick:self.total_ticks,kind:ReplayActionKind::Display(update.clone())});
        }
    }
    pub fn record_display_anchor(&mut self,board:&crate::DisplayBoard,absolute_tick:u64) {
        for update in board.snapshot(absolute_tick){ self.record_display(&update); }
    }

    pub fn record_next_mode(&mut self, mode: crate::MatchMode, seed:u64) {
        self.append_action(ReplayTickAction {tick:self.total_ticks,kind:ReplayActionKind::QueueMode{mode,seed}});
    }

    pub fn record_brawl_mode(&mut self, enabled: bool) {
        self.append_action(ReplayTickAction {
            tick: self.total_ticks, kind: ReplayActionKind::SetBrawlMode(enabled),
        });
    }

    pub fn record_boundary_crate(&mut self) {
        self.append_action(ReplayTickAction { tick: self.total_ticks, kind: ReplayActionKind::BoundaryCrate });
    }

    /// 记录步进前的沙盒/调试动作（绑定到即将推进的 `total_ticks`）。
    pub fn record_pre_action(&mut self, kind: ReplayActionKind) {
        if let ReplayActionKind::SetWeapon {slot, ..} | ReplayActionKind::SetEquipment {slot, ..} | ReplayActionKind::ApplyEquipment {slot, ..} = &kind {
            if let Some(key) = self.last_aim.get_mut(usize::from(*slot)) { *key = (u8::MAX,0,0); }
        }
        self.append_action(ReplayTickAction {
            tick: self.total_ticks,
            kind,
        });
    }

    /// 记录队内自由文本短消息（必须在 `record_tick_inputs` 之前调用，使 `tick` 对应本局 0-based 帧索引）。
    pub fn record_team_say(&mut self, slot: usize, text: &str) {
        if slot < usize::from(self.tank_count) {
            if let Some(clean) = sanitize_team_msg(text) {
                self.append_action(ReplayTickAction {
                    tick: self.total_ticks,
                    kind: ReplayActionKind::TeamSay {
                        slot: slot as u8,
                        text: clean,
                    },
                });
            }
        }
    }

    /// 记录当前帧的压缩 5 键输入并递增已录帧数。
    pub fn record_tick_inputs(&mut self, input_bytes: &[u8]) {
        if self.overflow || self.total_ticks >= MAX_REPLAY_TICKS { self.overflow=true; return; }
        let count = usize::from(self.tank_count);
        for idx in 0..count {
            let b = input_bytes.get(idx).copied().unwrap_or(0) & 0x1F;
            self.inputs.push(b);
        }
        self.total_ticks = self.total_ticks.saturating_add(1);
    }

    /// 记录刚刚完成的帧（`total_ticks - 1`）之后的乱斗额外刷箱动作。
    pub fn record_post_brawl_crate(&mut self) {
        if let Some(tick) = self.total_ticks.checked_sub(1) {
            self.append_action(ReplayTickAction {
                tick,
                kind: ReplayActionKind::BrawlSpawnCrate,
            });
        }
    }

    /// 导出当前录制结果为 `.ttrep` v2 回放；若不足 `min_ticks` 帧则返回 `None`。
    pub fn build_replay(&self, min_ticks: u32) -> Option<TtrepReplay> {
        if self.overflow || self.total_ticks < min_ticks || !(2..=MAX_TANKS as u8).contains(&self.tank_count) {
            return None;
        }
        Some(TtrepReplay {
            seed: self.seed,
            tank_count: self.tank_count,
            fixed_maze: self.fixed_maze,
            max_bullets: self.max_bullets,
            use_smooth_collision: self.use_smooth_collision,
            crate_max: self.crate_max,
            crate_interval_mult: self.crate_interval_mult,
            names: self.names.clone(),
            total_ticks: self.total_ticks,
            inputs: self.inputs.clone(),
            initial_state: Some(self.initial_state.clone()),
            tick_actions: self.tick_actions.clone(),
            portraits: Vec::new(),
            round: None,
        })
    }
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn slice(&mut self, len: usize) -> Result<&'a [u8], TtrepError> {
        if self.remaining() < len {
            return Err(TtrepError::Truncated);
        }
        let out = &self.bytes[self.pos..self.pos + len];
        self.pos += len;
        Ok(out)
    }

    fn exact<const N: usize>(&mut self) -> Result<[u8; N], TtrepError> {
        let s = self.slice(N)?;
        let mut out = [0u8; N];
        out.copy_from_slice(s);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, TtrepError> {
        Ok(self.slice(1)?[0])
    }

    fn bool(&mut self, field: &'static str) -> Result<bool, TtrepError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            v => Err(TtrepError::InvalidFlag(field, v)),
        }
    }

    fn u16(&mut self) -> Result<u16, TtrepError> {
        Ok(u16::from_le_bytes(self.exact::<2>()?))
    }

    fn u32(&mut self) -> Result<u32, TtrepError> {
        Ok(u32::from_le_bytes(self.exact::<4>()?))
    }

    fn u64(&mut self) -> Result<u64, TtrepError> {
        Ok(u64::from_le_bytes(self.exact::<8>()?))
    }

    fn f32(&mut self, field: &'static str) -> Result<f32, TtrepError> {
        let v = f32::from_le_bytes(self.exact::<4>()?);
        if v.is_finite() {
            Ok(v)
        } else {
            Err(TtrepError::InvalidFloat(field))
        }
    }

    fn f64(&mut self, field: &'static str) -> Result<f64, TtrepError> {
        let v = f64::from_le_bytes(self.exact::<8>()?);
        if v.is_finite() {
            Ok(v)
        } else {
            Err(TtrepError::InvalidFloat(field))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_bitmask_round_trips_all_five_controls() {
        for bits in 0..32u8 {
            let input = decode_input(bits);
            assert_eq!(encode_input(input), bits);
        }
        assert_eq!(decode_input(0xFF), decode_input(0x1F));
    }

    #[test]
    fn portraits_ride_along_after_the_actions_and_are_checked() {
        let base = TtrepReplay {
            seed: 7,
            tank_count: 3,
            fixed_maze: None,
            max_bullets: 5,
            use_smooth_collision: true,
            crate_max: 3,
            crate_interval_mult: 1.0,
            names: vec!["a".into(), "b".into(), "c".into()],
            total_ticks: 1,
            inputs: vec![0, 1, 2],
            initial_state: None,
            tick_actions: Vec::new(),
            round: None,
            portraits: vec![(2, vec![0xFF, 0xD8, 0xFF, 1]), (0, b"TTAP-like".to_vec())],
        };
        let bytes = base.encode().unwrap();
        assert_eq!(bytes[4], TTREP_VERSION_V2, "pictures need the v2 layout");
        assert_eq!(TtrepReplay::decode(&bytes).unwrap(), base);
        // Without pictures nothing is appended.
        let plain = TtrepReplay { portraits: Vec::new(), ..base.clone() };
        assert_eq!(TtrepReplay::decode(&plain.encode().unwrap()).unwrap(), plain);
        // A seat outside the game, a repeated seat or an oversized picture is refused.
        for bad in [
            vec![(3, vec![1])],
            vec![(1, vec![1]), (1, vec![2])],
            vec![(1, vec![0; MAX_REPLAY_PORTRAIT_BYTES + 1])],
            vec![(1, Vec::new())],
        ] {
            assert!(TtrepReplay { portraits: bad, ..base.clone() }.encode().is_err());
        }
        let mut tampered = bytes.clone();
        tampered.push(0);
        assert!(TtrepReplay::decode(&tampered).is_err());
        assert!(TtrepReplay::decode(&bytes[..bytes.len() - 1]).is_err());
    }

    #[test]
    fn arena_round_rides_after_the_pictures_and_old_files_are_unchanged() {
        let base = TtrepReplay {
            seed: 7,
            tank_count: 2,
            fixed_maze: None,
            max_bullets: 5,
            use_smooth_collision: true,
            crate_max: 3,
            crate_interval_mult: 1.0,
            names: vec!["a".into(), "b".into()],
            total_ticks: 1,
            inputs: vec![0, 1],
            initial_state: Some(vec![1, 2, 3]),
            tick_actions: Vec::new(),
            portraits: Vec::new(),
            round: None,
        };
        let plain = base.encode().unwrap();
        for with in [
            TtrepReplay { round: Some(3), ..base.clone() },
            TtrepReplay { round: Some(2), portraits: vec![(1, vec![9])], ..base.clone() },
            TtrepReplay { round: Some(4), initial_state: None, ..base.clone() },
        ] {
            let bytes = with.encode().unwrap();
            assert_eq!(bytes[4], TTREP_VERSION_V2);
            assert_eq!(TtrepReplay::decode(&bytes).unwrap(), with);
        }
        let three = TtrepReplay { round: Some(3), ..base.clone() }.encode().unwrap();
        assert_eq!(&three[..plain.len()], &plain[..], "the round is only appended");
        assert_eq!(TtrepReplay::decode(&plain).unwrap().round, None);
        assert!(TtrepReplay { round: Some(0), ..base.clone() }.encode().is_err());
        let mut zero = plain.clone();
        zero.extend_from_slice(b"ROND");
        zero.extend_from_slice(&0u32.to_le_bytes());
        assert!(TtrepReplay::decode(&zero).is_err());
        let mut twice = three.clone();
        twice.extend_from_slice(b"ROND");
        twice.extend_from_slice(&5u32.to_le_bytes());
        assert!(TtrepReplay::decode(&twice).is_err());
        assert!(TtrepReplay::decode(&three[..three.len() - 1]).is_err());
    }

    #[test]
    fn ttrep_truncates_long_chinese_names_on_utf8_char_boundary() {
        let long_zh = "坦克动荡纯正版".repeat(12); // > 128 UTF-8 bytes
        let replay = TtrepReplay {
            seed: 4399,
            tank_count: 2,
            fixed_maze: None,
            max_bullets: 5,
            use_smooth_collision: true,
            crate_max: 3,
            crate_interval_mult: 1.0,
            names: vec![long_zh, "Laika".to_string()],
            total_ticks: 2,
            inputs: vec![1, 2, 3, 4],
            initial_state: None,
            round: None,
            tick_actions: Vec::new(),
            portraits: Vec::new(),
        };
        let encoded = replay.encode().expect("encode ttrep with long Chinese name");
        let decoded = TtrepReplay::decode(&encoded).expect("decode must not fail UTF-8");
        assert!(decoded.names[0].len() <= MAX_NAME_BYTES);
        assert_eq!(decoded.names[1], "Laika");
        assert_eq!(decoded.inputs, replay.inputs);
    }

    #[test]
    fn ttrep_v2_round_recorder_replays_mouse_brawl_and_equipment_bit_exact() {
        let mut live = Battle::new_configured_round(
            2,
            BattleOptions::default(),
            None,
            4399,
            true,
            false,
        )
        .unwrap();
        let mut rec = RoundRecorder::start(&live, 4399, None, vec!["P1".into(), "Laika".into()]);
        let mut hits = Vec::new();
        for t in 0..40u32 {
            if t == 2 {
                rec.record_pre_action(ReplayActionKind::SetEquipment {
                    slot: 0,
                    equip_id: 2,
                });
                let _ = live.set_equipment(0, Some(EquipmentKind::ElToro));
            }
            if t == 5 {
                let p = Point::new(220.0, 140.0);
                rec.record_mouse_aim(0, 1, p.x as f32, p.y as f32);
                live.set_mouse_aim(0, Some(p));
                live.set_remote_aim(0, Some(p));
            }
            let b0 = if t == 6 { BIT_FIRE } else { BIT_FORWARD };
            let b1 = BIT_LEFT;
            rec.record_tick_inputs(&[b0, b1]);
            live.step_into(&[decode_input(b0), decode_input(b1)], &mut hits)
                .unwrap();
            if t == 15 {
                let _ = live.debug_spawn_crate();
                rec.record_post_brawl_crate();
            }
        }
        let expected_sum = live.state_checksum();
        let replay = rec.build_replay(1).expect("build v2 replay");
        let bytes = replay.encode().expect("encode v2");
        assert_eq!(bytes[4], TTREP_VERSION_V2);
        let decoded = TtrepReplay::decode(&bytes).expect("decode v2");
        assert_eq!(decoded, replay);

        let mut pb = decoded.build_battle().expect("build v2 battle");
        let mut inp_buf = Vec::new();
        let mut hit_buf = Vec::new();
        for t in 0..decoded.total_ticks {
            assert!(decoded.step_replay_tick(&mut pb, t, &mut inp_buf, &mut hit_buf));
        }
        assert_eq!(pb.state_checksum(), expected_sum);
    }

    #[test]
    fn sanitize_team_msg_trims_replaces_controls_and_truncates_utf8_cleanly() {
        assert_eq!(sanitize_team_msg(""), None);
        assert_eq!(sanitize_team_msg("   \t\r\n\0  "), None);
        assert_eq!(
            sanitize_team_msg("  flank\r\nleft\0now  "),
            Some("flank  left now".to_string())
        );

        // > 64 Chinese characters (> 256 UTF-8 bytes) must truncate to 64 chars and <= 256 bytes.
        let long_zh = "集火右下角敌方坦克".repeat(12); // 108 chars, 324 bytes
        let clean_zh = sanitize_team_msg(&long_zh).expect("non-empty sanitized Chinese");
        assert_eq!(clean_zh.chars().count(), MAX_TEAM_MSG_CHARS);
        assert!(clean_zh.len() <= MAX_TEAM_MSG_BYTES);

        // Trailing whitespace exposed by 64-char truncation must be trimmed off the end.
        let space_at_boundary = format!("{}   extra", "a".repeat(62));
        assert_eq!(
            sanitize_team_msg(&space_at_boundary),
            Some("a".repeat(62))
        );
    }

    #[test]
    fn ttrep_v2_team_say_round_trips_and_never_alters_physics_checksum() {
        let mut live = Battle::new_configured_round(
            4,
            BattleOptions::default(),
            None,
            2026,
            true,
            true,
        )
        .unwrap();
        let names = vec!["P1".into(), "P2".into(), "P3".into(), "P4".into()];
        let mut rec_with_say = RoundRecorder::start(&live, 2026, None, names.clone());
        let mut rec_plain = RoundRecorder::start(&live, 2026, None, names);
        let mut hits = Vec::new();
        let long_msg = "包夹中路抢道具".repeat(15);

        for t in 0..20u32 {
            if t == 0 {
                rec_with_say.record_team_say(0, "  rush\nmid  ");
                rec_with_say.record_team_say(0, "   \r\n\0 "); // blank ignored
                rec_with_say.record_team_say(9, "out of range"); // invalid slot ignored
            }
            if t == 7 {
                rec_with_say.record_team_say(1, &long_msg);
            }
            let row = [BIT_FORWARD, BIT_RIGHT, BIT_LEFT, BIT_FIRE];
            rec_with_say.record_tick_inputs(&row);
            rec_plain.record_tick_inputs(&row);
            let inputs = row.map(decode_input);
            live.step_into(&inputs, &mut hits).unwrap();
        }

        let expected_sum = live.state_checksum();
        let replay = rec_with_say.build_replay(1).expect("build replay with say");
        let bytes = replay.encode().expect("encode v2 with team_say");
        let decoded = TtrepReplay::decode(&bytes).expect("decode v2 with team_say");
        assert_eq!(decoded, replay);

        let expected_long = sanitize_team_msg(&long_msg).unwrap();
        assert_eq!(
            decoded.team_messages(),
            vec![(0, 0, "rush mid"), (7, 1, expected_long.as_str())]
        );

        let mut pb_say = decoded.build_battle().unwrap();
        let plain_replay = rec_plain.build_replay(1).unwrap();
        let mut pb_plain = plain_replay.build_battle().unwrap();
        let mut inp_buf = Vec::new();
        let mut hit_buf = Vec::new();
        for t in 0..decoded.total_ticks {
            assert!(decoded.step_replay_tick(&mut pb_say, t, &mut inp_buf, &mut hit_buf));
            assert!(plain_replay.step_replay_tick(&mut pb_plain, t, &mut inp_buf, &mut hit_buf));
            assert_eq!(pb_say.state_checksum(), pb_plain.state_checksum());
        }
        assert_eq!(pb_say.state_checksum(), expected_sum);

        // Verify decoder rejects oversized team_say payload (> MAX_TEAM_MSG_BYTES).
        let mut bad_bytes = plain_replay.encode().unwrap();
        // Replace act_len == 0 at end of v2 payload with 1 oversized tag=7 action.
        let act_len_offset = bad_bytes.len() - 4;
        bad_bytes[act_len_offset..].copy_from_slice(&1u32.to_le_bytes());
        bad_bytes.extend_from_slice(&0u32.to_le_bytes()); // tick = 0
        bad_bytes.push(7); // tag = TeamSay
        bad_bytes.push(0); // slot = 0
        let over_len = (MAX_TEAM_MSG_BYTES + 1) as u16;
        bad_bytes.extend_from_slice(&over_len.to_le_bytes());
        bad_bytes.resize(bad_bytes.len() + usize::from(over_len), b'x');
        assert_eq!(
            TtrepReplay::decode(&bad_bytes),
            Err(TtrepError::LimitExceeded("team_say"))
        );
    }
}

#[cfg(test)]
mod t8_capacity {
    use super::*;
    #[test] fn bounded_actions_and_early_rollover() {
        let b=Battle::new_configured_round(2,BattleOptions::default(),None,7,false,false).unwrap();
        let mut rec=RoundRecorder::start(&b,7,None,vec![]); rec.record_tick_inputs(&[0,0]);
        rec.action_bytes=1024*1024; assert!(rec.needs_segment());
        assert!(rec.build_replay(1).is_some());
        rec.tick_actions.resize(MAX_TICK_ACTIONS,ReplayTickAction{tick:0,kind:ReplayActionKind::SpawnCrate});
        rec.record_mouse_aim(0,2,10.,10.);rec.record_tick_inputs(&[0,0]);
        assert!(rec.overflowed());assert_eq!(rec.total_ticks(),1);assert_eq!(rec.tick_actions.len(),MAX_TICK_ACTIONS);
    }
}
