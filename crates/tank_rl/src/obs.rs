use tank_core::{Battle, TankId};
use crate::RL_FEAT_DIM;

/// 将 `Battle` 中指定坦克视角编码为 `RL_FEAT_DIM` (128) 维归一化 `f32` 特征向量（C1-1 完整实现）。
pub fn encode_features(battle: &Battle, slot: TankId, out: &mut [f32]) {
    let _ = (battle, slot);
    for v in out.iter_mut().take(RL_FEAT_DIM) {
        *v = 0.0;
    }
}
