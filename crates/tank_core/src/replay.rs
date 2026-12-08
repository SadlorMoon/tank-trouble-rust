//! 纯净 4399 v4.0 确定性输入位掩码与 `.ttrep` v1 二进制回放编解码器（零外部依赖，兼容 Native 与 wasm32）。

use std::fmt;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use crate::battle::{Battle, BattleError};
use crate::config::{BattleOptions, BattleSettings, CrateSettings, MazeOptions, MAX_TANKS};
use crate::tank::TankInput;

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
const MAX_NAME_BYTES: usize = 128;
const MAX_REPLAY_TICKS: u32 = 1_000_000;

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
        Battle::new_random_round_with_options(
            usize::from(self.tank_count),
            self.battle_options(),
            self.fixed_maze,
            self.seed,
        )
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

        let mut buf = Vec::with_capacity(64 + self.inputs.len());
        buf.extend_from_slice(&TTREP_MAGIC);
        buf.push(TTREP_VERSION);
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
        Ok(buf)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, TtrepError> {
        let mut r = Reader::new(bytes);
        let magic = r.exact::<4>()?;
        if magic != TTREP_MAGIC {
            return Err(TtrepError::InvalidMagic);
        }
        let version = r.u8()?;
        if version != TTREP_VERSION {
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
        };
        let encoded = replay.encode().expect("encode ttrep with long Chinese name");
        let decoded = TtrepReplay::decode(&encoded).expect("decode must not fail UTF-8");
        assert!(decoded.names[0].len() <= MAX_NAME_BYTES);
        assert_eq!(decoded.names[1], "Laika");
        assert_eq!(decoded.inputs, replay.inputs);
    }
}
