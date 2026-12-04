//! Shared RL observation, action, reward, and serializable MLP policy contracts (locked in Wave C0).

use serde::{Deserialize, Serialize};
use tank_core::TankInput;

/// 紧凑离散动作空间（18 动作：9 种移动转向组合 × 开火/不开火，完全等价于 5 键布尔子集）。
pub const RL_ACTION_COUNT: usize = 18;

/// 将离散动作编号 `0..18` 解码为标准 5 键 `TankInput`。
#[inline]
pub const fn decode_discrete_action(action: usize) -> TankInput {
    let a = if action < RL_ACTION_COUNT { action } else { 0 };
    let fire = (a / 9) == 1;
    let mv = a % 9;
    let (forward, backward, left, right) = match mv {
        0 => (false, false, false, false),
        1 => (true, false, false, false),
        2 => (false, true, false, false),
        3 => (false, false, true, false),
        4 => (false, false, false, true),
        5 => (true, false, true, false),
        6 => (true, false, false, true),
        7 => (false, true, true, false),
        _ => (false, true, false, true),
    };
    TankInput {
        forward,
        backward,
        left,
        right,
        fire,
    }
}

/// 扩展结构化 RL 特征向量维度（128 维稠密 f32：自身状态 + 16 向射线探测 + 最近敌车 + 最近威胁弹幕 + 箱子/空投 + 缩圈）。
pub const RL_FEAT_DIM: usize = 128;

/// 奖励塑形配置。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RewardConfig {
    pub kill_enemy: f32,
    pub round_win: f32,
    pub death_penalty: f32,
    pub friendly_fire_penalty: f32,
    pub crate_pickup: f32,
    pub survival_per_tick: f32,
    pub stall_penalty: f32,
    pub approach_enemy_scale: f32,
}

impl Default for RewardConfig {
    fn default() -> Self {
        Self {
            kill_enemy: 1.0,
            round_win: 2.0,
            death_penalty: -1.0,
            friendly_fire_penalty: -1.5,
            crate_pickup: 0.25,
            survival_per_tick: 0.001,
            stall_penalty: -0.002,
            approach_enemy_scale: 0.01,
        }
    }
}

/// 批量并行环境配置。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VecEnvConfig {
    pub num_envs: usize,
    pub tank_count: usize,
    pub num_threads: usize,
    pub max_episode_ticks: u32,
    pub base_seed: u64,
    pub arena_balanced: bool,
    pub lives_per_tank: u8,
    pub airdrop_enabled: bool,
    pub storm_start_tick: Option<u32>,
    pub reward: RewardConfig,
}

impl Default for VecEnvConfig {
    fn default() -> Self {
        Self {
            num_envs: 32,
            tank_count: 2,
            num_threads: 4,
            max_episode_ticks: 600,
            base_seed: 2026,
            arena_balanced: true,
            lives_per_tank: 1,
            airdrop_enabled: false,
            storm_start_tick: None,
            reward: RewardConfig::default(),
        }
    }
}

/// 单步批量返回结果（扁平内存布局，零逐环境小分配）。
#[derive(Clone, Debug)]
pub struct VecStepBatch {
    /// 长度 = `num_envs * RL_FEAT_DIM`
    pub obs: Vec<f32>,
    /// 长度 = `num_envs`
    pub rewards: Vec<f32>,
    /// 长度 = `num_envs`
    pub dones: Vec<bool>,
    /// 本步统计
    pub total_kills: u32,
    pub total_wins: u32,
    pub total_deaths: u32,
}

/// 可序列化轻量 2 层 MLP 策略权重（`RL_FEAT_DIM -> hidden -> RL_ACTION_COUNT`，纯 Rust 推理 < 0.05 ms/tick）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolicyWeights {
    pub version: u32,
    pub name: String,
    pub input_dim: usize,
    pub hidden_dim: usize,
    pub output_dim: usize,
    /// 行主序 `[hidden_dim * input_dim]`
    pub w1: Vec<f32>,
    /// `[hidden_dim]`
    pub b1: Vec<f32>,
    /// 行主序 `[output_dim * hidden_dim]`
    pub w2: Vec<f32>,
    /// `[output_dim]`
    pub b2: Vec<f32>,
    #[serde(default)]
    pub training_steps: u64,
    #[serde(default)]
    pub eval_win_rate: f32,
}
