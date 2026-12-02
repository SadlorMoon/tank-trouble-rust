//! 确定性对局录制与回放校验。
//!
//! 仅记录初始参数、随机种子与每 tick 的 5 位布尔输入流，不依赖外部序列化库，
//! 可在 Native 与 WASM 环境下逐帧复现完全一致的物理结果。

use crate::battle::{Battle, BattleError};
use crate::config::{BattleOptions, MazeOptions};
use crate::snapshot::RenderSnapshot;
use crate::tank::TankInput;
use crate::weapon::WeaponKind;

const BIT_FORWARD: u8 = 1 << 0;
const BIT_BACKWARD: u8 = 1 << 1;
const BIT_LEFT: u8 = 1 << 2;
const BIT_RIGHT: u8 = 1 << 3;
const BIT_FIRE: u8 = 1 << 4;

/// 将 5 键输入压缩为低 5 位掩码。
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
pub const fn decode_input(mask: u8) -> TankInput {
    TankInput {
        forward: mask & BIT_FORWARD != 0,
        backward: mask & BIT_BACKWARD != 0,
        left: mask & BIT_LEFT != 0,
        right: mask & BIT_RIGHT != 0,
        fire: mask & BIT_FIRE != 0,
    }
}

/// 轻量确定性回放记录。
#[derive(Clone, Debug, PartialEq)]
pub struct Replay {
    tank_count: usize,
    options: BattleOptions,
    fixed_maze: Option<MazeOptions>,
    seed: u64,
    enabled_specials: Vec<WeaponKind>,
    packed_inputs: Vec<u8>,
}

impl Replay {
    pub fn new(
        tank_count: usize,
        options: BattleOptions,
        fixed_maze: Option<MazeOptions>,
        seed: u64,
        enabled_specials: impl Into<Vec<WeaponKind>>,
    ) -> Self {
        Self {
            tank_count,
            options,
            fixed_maze,
            seed,
            enabled_specials: enabled_specials.into(),
            packed_inputs: Vec::new(),
        }
    }

    pub const fn tank_count(&self) -> usize {
        self.tank_count
    }

    pub const fn options(&self) -> BattleOptions {
        self.options
    }

    pub const fn fixed_maze(&self) -> Option<MazeOptions> {
        self.fixed_maze
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    pub fn enabled_specials(&self) -> &[WeaponKind] {
        &self.enabled_specials
    }

    pub fn ticks(&self) -> usize {
        self.packed_inputs
            .len()
            .checked_div(self.tank_count)
            .unwrap_or(0)
    }

    pub fn packed_inputs(&self) -> &[u8] {
        &self.packed_inputs
    }

    /// 追加单 tick 的全部坦克输入。输入数量不匹配时返回错误且不污染已录内容。
    pub fn record_tick(&mut self, inputs: &[TankInput]) -> Result<(), BattleError> {
        if inputs.len() != self.tank_count {
            return Err(BattleError::InputCount {
                expected: self.tank_count,
                actual: inputs.len(),
            });
        }
        self.packed_inputs
            .extend(inputs.iter().copied().map(encode_input));
        Ok(())
    }

    /// 读取指定 tick 的输入切片。
    pub fn tick_inputs(&self, tick: usize) -> Option<Vec<TankInput>> {
        let start = tick.checked_mul(self.tank_count)?;
        let end = start.checked_add(self.tank_count)?;
        let slice = self.packed_inputs.get(start..end)?;
        Some(slice.iter().copied().map(decode_input).collect())
    }

    /// 按录制配置构造初始对战实例。
    pub fn start_battle(&self) -> Result<Battle, BattleError> {
        let mut battle = Battle::new_random_round_with_options(
            self.tank_count,
            self.options,
            self.fixed_maze,
            self.seed,
        )?;
        battle.set_enabled_specials(&self.enabled_specials);
        Ok(battle)
    }

    /// 从头按录入流完整重演整场对局。
    pub fn play(&self) -> Result<Battle, BattleError> {
        let mut battle = self.start_battle()?;
        let mut scratch = vec![TankInput::default(); self.tank_count];
        for chunk in self.packed_inputs.chunks_exact(self.tank_count) {
            for (slot, &mask) in scratch.iter_mut().zip(chunk) {
                *slot = decode_input(mask);
            }
            battle.step(&scratch)?;
        }
        Ok(battle)
    }

    /// 重演整场对局并校验终态快照是否与预期逐字段一致。
    pub fn verify_snapshot(&self, expected: &RenderSnapshot) -> Result<bool, BattleError> {
        let battle = self.play()?;
        Ok(battle.snapshot() == *expected)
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
    fn replay_reproduces_multi_tick_battle_bit_for_bit() {
        let options = BattleOptions::default();
        let maze = Some(MazeOptions {
            width: 6,
            height: 5,
            open_dead_ends: false,
        });
        let specials = WeaponKind::IMPLEMENTED_SPECIALS.to_vec();
        let mut replay = Replay::new(2, options, maze, 2026, specials.clone());
        let mut live = Battle::new_random_round_with_options(2, options, maze, 2026).unwrap();
        live.set_enabled_specials(&specials);

        for tick in 0..400u32 {
            let inputs = [
                TankInput {
                    forward: tick % 9 < 6,
                    backward: tick % 17 == 0,
                    left: tick % 11 < 3,
                    right: tick % 13 < 2,
                    fire: tick % 19 == 0,
                },
                TankInput {
                    forward: tick % 7 < 4,
                    backward: tick % 15 < 2,
                    left: tick % 13 < 4,
                    right: tick % 17 < 3,
                    fire: tick % 23 == 0,
                },
            ];
            replay.record_tick(&inputs).unwrap();
            live.step(&inputs).unwrap();
        }

        let expected = live.snapshot();
        assert_eq!(replay.ticks(), 400);
        assert!(replay.verify_snapshot(&expected).unwrap());

        // 篡改任一 tick 的输入应导致终态不再匹配。
        let mut tampered = replay.clone();
        tampered.packed_inputs[0] ^= BIT_FIRE;
        assert!(!tampered.verify_snapshot(&expected).unwrap());
    }

    #[test]
    fn record_tick_rejects_mismatched_input_count_without_mutating() {
        let mut replay = Replay::new(2, BattleOptions::default(), None, 1, vec![]);
        let err = replay.record_tick(&[TankInput::default()]).unwrap_err();
        assert_eq!(
            err,
            BattleError::InputCount {
                expected: 2,
                actual: 1
            }
        );
        assert_eq!(replay.ticks(), 0);
    }
}
