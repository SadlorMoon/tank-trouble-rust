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
const MAX_NAME_BYTES: usize = 128;
const MAX_REPLAY_TICKS: u32 = 1_000_000;
const MAX_INITIAL_STATE_BYTES: usize = 256 * 1024;
const MAX_TICK_ACTIONS: usize = 200_000;

/// 非 5 键的确定性每帧附加动作（用于 `.ttrep` v2 100% 比特精确还原鼠标瞄准、乱斗额外刷箱与沙盒测试）。
#[derive(Clone, Copy, Debug, PartialEq)]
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
}

#[derive(Clone, Copy, Debug, PartialEq)]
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
        if let Some(state_bytes) = &self.initial_state {
            return Battle::from_state_bytes(state_bytes)
                .map_err(|_| BattleError::InvalidTankCount { count: 0 });
        }
        Battle::new_random_round_with_options(
            usize::from(self.tank_count),
            self.battle_options(),
            self.fixed_maze,
            self.seed,
        )
    }

    /// 将 `tick_index` 步进前需要生效的附加动作（鼠标瞄准、沙盒调试等）应用到 `battle`。
    pub fn apply_pre_step_actions(&self, battle: &mut Battle, tick_index: u32) {
        for act in self.tick_actions.iter().filter(|a| a.tick == tick_index) {
            match act.kind {
                ReplayActionKind::ClearAim { slot } => {
                    let s = usize::from(slot);
                    battle.set_mouse_aim(s, None);
                    battle.set_remote_aim(s, None);
                }
                ReplayActionKind::MouseAim { slot, x, y } => {
                    let s = usize::from(slot);
                    let p = Point::new(f64::from(x), f64::from(y));
                    battle.set_mouse_aim(s, Some(p));
                    battle.set_remote_aim(s, Some(p));
                }
                ReplayActionKind::RemoteAim { slot, x, y } => {
                    let s = usize::from(slot);
                    let p = Point::new(f64::from(x), f64::from(y));
                    battle.set_mouse_aim(s, None);
                    battle.set_remote_aim(s, Some(p));
                }
                ReplayActionKind::SpawnCrate => {
                    let _ = battle.debug_spawn_crate();
                }
                ReplayActionKind::SetWeapon { slot, weapon_id } => {
                    if let Some(w) = weapon_from_id(weapon_id) {
                        let _ = battle.debug_set_weapon(usize::from(slot), w);
                    }
                }
                ReplayActionKind::SetEquipment { slot, equip_id } => {
                    let s = usize::from(slot);
                    let eq = match equip_id {
                        0 => None,
                        1 => Some(EquipmentKind::Shield),
                        2 => Some(EquipmentKind::ElToro),
                        _ => continue,
                    };
                    if eq == Some(EquipmentKind::ElToro) {
                        let _ = battle.debug_set_weapon(s, WeaponKind::Bullet);
                    }
                    if eq.is_some() {
                        let _ = battle.set_equipment(s, None);
                    }
                    let _ = battle.set_equipment(s, eq);
                }
                ReplayActionKind::BrawlSpawnCrate => {}
            }
        }
    }

    /// 将 `tick_index` 步进后需要生效的附加动作（乱斗定时刷箱）应用到 `battle`。
    pub fn apply_post_step_actions(&self, battle: &mut Battle, tick_index: u32) {
        for act in self.tick_actions.iter().filter(|a| a.tick == tick_index) {
            if matches!(act.kind, ReplayActionKind::BrawlSpawnCrate) {
                let _ = battle.debug_spawn_crate();
            }
        }
    }

    /// 完整推进回放的第 `tick_index` 帧（前动作 -> `step_into` -> 后动作）。
    pub fn step_replay_tick(
        &self,
        battle: &mut Battle,
        tick_index: u32,
        inputs_buf: &mut Vec<TankInput>,
        hits_buf: &mut Vec<Hit>,
    ) -> bool {
        let Some(row) = self.tick_inputs(tick_index) else {
            return false;
        };
        let count = usize::from(self.tank_count);
        self.apply_pre_step_actions(battle, tick_index);
        inputs_buf.clear();
        for &b in &row[..count] {
            inputs_buf.push(decode_input(b));
        }
        if battle.step_into(inputs_buf, hits_buf).is_err() {
            return false;
        }
        self.apply_post_step_actions(battle, tick_index);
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

        let is_v2 = self.initial_state.is_some() || !self.tick_actions.is_empty();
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
                match act.kind {
                    ReplayActionKind::ClearAim { slot } => {
                        buf.push(0);
                        buf.push(slot);
                    }
                    ReplayActionKind::MouseAim { slot, x, y } => {
                        buf.push(1);
                        buf.push(slot);
                        buf.extend_from_slice(&x.to_le_bytes());
                        buf.extend_from_slice(&y.to_le_bytes());
                    }
                    ReplayActionKind::RemoteAim { slot, x, y } => {
                        buf.push(2);
                        buf.push(slot);
                        buf.extend_from_slice(&x.to_le_bytes());
                        buf.extend_from_slice(&y.to_le_bytes());
                    }
                    ReplayActionKind::SpawnCrate => {
                        buf.push(3);
                    }
                    ReplayActionKind::SetWeapon { slot, weapon_id } => {
                        buf.push(4);
                        buf.push(slot);
                        buf.push(weapon_id);
                    }
                    ReplayActionKind::SetEquipment { slot, equip_id } => {
                        buf.push(5);
                        buf.push(slot);
                        buf.push(equip_id);
                    }
                    ReplayActionKind::BrawlSpawnCrate => {
                        buf.push(6);
                    }
                }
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
                    other => return Err(TtrepError::InvalidFlag("tick_action_tag", other)),
                };
                tick_actions.push(ReplayTickAction { tick, kind });
            }
            (initial_state, tick_actions)
        } else {
            (None, Vec::new())
        };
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
            last_aim: [(0, 0, 0); MAX_TANKS],
        }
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
        self.tick_actions.push(ReplayTickAction {
            tick: self.total_ticks,
            kind,
        });
    }

    /// 记录步进前的沙盒/调试动作（绑定到即将推进的 `total_ticks`）。
    pub fn record_pre_action(&mut self, kind: ReplayActionKind) {
        self.tick_actions.push(ReplayTickAction {
            tick: self.total_ticks,
            kind,
        });
    }

    /// 记录当前帧的压缩 5 键输入并递增已录帧数。
    pub fn record_tick_inputs(&mut self, input_bytes: &[u8]) {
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
            self.tick_actions.push(ReplayTickAction {
                tick,
                kind: ReplayActionKind::BrawlSpawnCrate,
            });
        }
    }

    /// 导出当前录制结果为 `.ttrep` v2 回放；若不足 `min_ticks` 帧则返回 `None`。
    pub fn build_replay(&self, min_ticks: u32) -> Option<TtrepReplay> {
        if self.total_ticks < min_ticks || !(2..=MAX_TANKS as u8).contains(&self.tank_count) {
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
            tick_actions: Vec::new(),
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
}
