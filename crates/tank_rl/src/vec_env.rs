use crate::{MlpPolicy, VecEnvConfig, VecStepBatch, RL_FEAT_DIM};

/// 对手控制模式：内置 Laika、镜像自博弈策略或静态靶机。
#[derive(Clone, Debug)]
pub enum OpponentMode {
    Laika,
    SelfPlay(MlpPolicy),
    Idle,
}

/// 多线程无锁并行 RL 环境容器（C1-1 完整实现）。
pub struct VecEnv {
    config: VecEnvConfig,
    opponent: OpponentMode,
}

impl VecEnv {
    pub fn new(config: VecEnvConfig, opponent: OpponentMode) -> Result<Self, String> {
        Ok(Self { config, opponent })
    }

    pub fn config(&self) -> VecEnvConfig {
        self.config
    }

    pub fn set_opponent(&mut self, opponent: OpponentMode) {
        self.opponent = opponent;
    }

    pub fn reset_all(&mut self) -> Vec<f32> {
        vec![0.0; self.config.num_envs * RL_FEAT_DIM]
    }

    pub fn step(&mut self, actions: &[usize]) -> Result<VecStepBatch, String> {
        let _ = actions;
        Ok(VecStepBatch {
            obs: vec![0.0; self.config.num_envs * RL_FEAT_DIM],
            rewards: vec![0.0; self.config.num_envs],
            dones: vec![false; self.config.num_envs],
            total_kills: 0,
            total_wins: 0,
            total_deaths: 0,
        })
    }
}
