//! 零依赖确定性二进制状态编解码辅助器，用于 `Battle::to_state_bytes` / `Battle::from_state_bytes`
//! （供远程联机中途观战、断线重连与偶发校验失步自愈使用，完全兼容 native 与 wasm32）。

use crate::battle::RoundPhase;
use crate::config::{
    BattleSettings, CrateSettings, FriendlyFirePolicy, MazeOptions, MazeSymmetry, RuleProfile,
};
use crate::equipment::EquipmentKind;
use crate::math::Point;
use crate::maze::Cell;
use crate::tank::TankPose;
use crate::weapon::WeaponKind;

pub(crate) const STATE_MAGIC: [u8; 4] = *b"TTST";
pub(crate) const STATE_VERSION: u8 = 2;

pub(crate) struct BinWriter {
    buf: Vec<u8>,
}

impl BinWriter {
    pub(crate) fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    #[inline]
    pub(crate) fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    #[inline]
    pub(crate) fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    #[inline]
    pub(crate) fn write_bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }

    #[inline]
    pub(crate) fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn write_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn write_f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn write_point(&mut self, p: Point) {
        self.write_f64(p.x);
        self.write_f64(p.y);
    }

    #[inline]
    pub(crate) fn write_pose(&mut self, pose: TankPose) {
        self.write_point(pose.position);
        self.write_f64(pose.angle_deg);
    }

    #[inline]
    pub(crate) fn write_cell(&mut self, c: Cell) {
        self.write_u32(c.x);
        self.write_u32(c.y);
    }

    #[inline]
    pub(crate) fn write_weapon(&mut self, w: WeaponKind) {
        let tag = match w {
            WeaponKind::Bullet => 0,
            WeaponKind::Laser => 1,
            WeaponKind::Frag => 2,
            WeaponKind::Gatling => 3,
            WeaponKind::Homing => 4,
            WeaponKind::RcMissile => 5,
            WeaponKind::DeathRay => 6,
            WeaponKind::Mine => 7,
        };
        self.write_u8(tag);
    }

    pub(crate) fn write_rule_profile(&mut self, p: RuleProfile) {
        self.write_u8(match p {
            RuleProfile::Classic4399 => 0,
            RuleProfile::ArenaBalanced => 1,
        });
    }

    pub(crate) fn write_friendly_fire(&mut self, ff: FriendlyFirePolicy) {
        self.write_u8(match ff {
            FriendlyFirePolicy::Full => 0,
            FriendlyFirePolicy::SelfOnly => 1,
            FriendlyFirePolicy::Off => 2,
        });
    }

    pub(crate) fn write_round_phase(&mut self, phase: RoundPhase) {
        match phase {
            RoundPhase::Playing => {
                self.write_u8(0);
                self.write_u16(0);
            }
            RoundPhase::Aftermath { ticks_left } => {
                self.write_u8(1);
                self.write_u16(ticks_left);
            }
            RoundPhase::Frozen { ticks_left } => {
                self.write_u8(2);
                self.write_u16(ticks_left);
            }
            RoundPhase::Reset { ticks_left } => {
                self.write_u8(3);
                self.write_u16(ticks_left);
            }
        }
    }

    pub(crate) fn write_battle_settings(&mut self, s: BattleSettings) {
        self.write_u32(s.max_bullets as u32);
        self.write_bool(s.use_smooth_collision);
    }

    pub(crate) fn write_crate_settings(&mut self, c: CrateSettings) {
        self.write_u32(c.max_crates() as u32);
        self.write_f64(c.spawn_interval_multiplier());
    }

    pub(crate) fn write_maze_options(&mut self, m: MazeOptions) {
        self.write_u32(m.width);
        self.write_u32(m.height);
        self.write_bool(m.open_dead_ends);
    }

    pub(crate) fn write_maze_symmetry(&mut self, sym: MazeSymmetry) {
        self.write_u8(match sym {
            MazeSymmetry::None => 0,
            MazeSymmetry::MirrorX => 1,
            MazeSymmetry::Point180 => 2,
        });
    }

    pub(crate) fn write_equipment_kind(&mut self, kind: EquipmentKind) {
        self.write_u8(match kind {
            EquipmentKind::ElToro => 0,
            EquipmentKind::Shield => 1,
            EquipmentKind::ElectroShield => 2,
        });
    }
}

pub(crate) struct BinReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> BinReader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    pub(crate) fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    pub(crate) fn read_exact<const N: usize>(&mut self) -> Result<[u8; N], String> {
        if self.remaining() < N {
            return Err("状态快照数据意外截断".to_string());
        }
        let mut out = [0u8; N];
        out.copy_from_slice(&self.bytes[self.pos..self.pos + N]);
        self.pos += N;
        Ok(out)
    }

    pub(crate) fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_exact::<1>()?[0])
    }

    pub(crate) fn read_bool(&mut self) -> Result<bool, String> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            v => Err(format!("无效布尔标志: {v}")),
        }
    }

    pub(crate) fn read_u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.read_exact::<2>()?))
    }

    pub(crate) fn read_u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.read_exact::<4>()?))
    }

    pub(crate) fn read_u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.read_exact::<8>()?))
    }

    pub(crate) fn read_f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.read_exact::<8>()?))
    }

    pub(crate) fn read_len(&mut self, max: usize) -> Result<usize, String> {
        let len = self.read_u32()? as usize;
        if len > max {
            return Err(format!("状态快照数组长度 {len} 超过安全上限 {max}"));
        }
        Ok(len)
    }

    pub(crate) fn read_point(&mut self) -> Result<Point, String> {
        Ok(Point::new(self.read_f64()?, self.read_f64()?))
    }

    pub(crate) fn read_pose(&mut self) -> Result<TankPose, String> {
        Ok(TankPose::new(self.read_point()?, self.read_f64()?))
    }

    pub(crate) fn read_cell(&mut self) -> Result<Cell, String> {
        Ok(Cell::new(self.read_u32()?, self.read_u32()?))
    }

    pub(crate) fn read_weapon(&mut self) -> Result<WeaponKind, String> {
        match self.read_u8()? {
            0 => Ok(WeaponKind::Bullet),
            1 => Ok(WeaponKind::Laser),
            2 => Ok(WeaponKind::Frag),
            3 => Ok(WeaponKind::Gatling),
            4 => Ok(WeaponKind::Homing),
            5 => Ok(WeaponKind::RcMissile),
            6 => Ok(WeaponKind::DeathRay),
            7 => Ok(WeaponKind::Mine),
            v => Err(format!("未知武器编号: {v}")),
        }
    }

    pub(crate) fn read_rule_profile(&mut self) -> Result<RuleProfile, String> {
        match self.read_u8()? {
            0 => Ok(RuleProfile::Classic4399),
            1 => Ok(RuleProfile::ArenaBalanced),
            v => Err(format!("未知规则集编号: {v}")),
        }
    }

    pub(crate) fn read_friendly_fire(&mut self) -> Result<FriendlyFirePolicy, String> {
        match self.read_u8()? {
            0 => Ok(FriendlyFirePolicy::Full),
            1 => Ok(FriendlyFirePolicy::SelfOnly),
            2 => Ok(FriendlyFirePolicy::Off),
            v => Err(format!("未知友伤策略编号: {v}")),
        }
    }

    pub(crate) fn read_round_phase(&mut self) -> Result<RoundPhase, String> {
        let tag = self.read_u8()?;
        let ticks_left = self.read_u16()?;
        match tag {
            0 => Ok(RoundPhase::Playing),
            1 => Ok(RoundPhase::Aftermath { ticks_left }),
            2 => Ok(RoundPhase::Frozen { ticks_left }),
            3 => Ok(RoundPhase::Reset { ticks_left }),
            v => Err(format!("未知回合阶段编号: {v}")),
        }
    }

    pub(crate) fn read_battle_settings(&mut self) -> Result<BattleSettings, String> {
        Ok(BattleSettings {
            max_bullets: self.read_u32()? as usize,
            use_smooth_collision: self.read_bool()?,
        })
    }

    pub(crate) fn read_crate_settings(&mut self) -> Result<CrateSettings, String> {
        let max_crates = self.read_u32()? as usize;
        let mult = self.read_f64()?;
        Ok(CrateSettings::new(max_crates, mult))
    }

    pub(crate) fn read_maze_options(&mut self) -> Result<MazeOptions, String> {
        Ok(MazeOptions {
            width: self.read_u32()?,
            height: self.read_u32()?,
            open_dead_ends: self.read_bool()?,
        })
    }

    pub(crate) fn read_maze_symmetry(&mut self) -> Result<MazeSymmetry, String> {
        match self.read_u8()? {
            0 => Ok(MazeSymmetry::None),
            1 => Ok(MazeSymmetry::MirrorX),
            2 => Ok(MazeSymmetry::Point180),
            v => Err(format!("未知对称模式编号: {v}")),
        }
    }

    pub(crate) fn read_equipment_kind(&mut self) -> Result<EquipmentKind, String> {
        match self.read_u8()? {
            0 => Ok(EquipmentKind::ElToro),
            1 => Ok(EquipmentKind::Shield),
            2 => Ok(EquipmentKind::ElectroShield),
            v => Err(format!("未知装备类型编号: {v}")),
        }
    }
}
