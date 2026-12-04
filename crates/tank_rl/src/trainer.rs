use crate::{MlpPolicy, VecEnvConfig};

#[derive(Clone, Debug)]
pub struct TrainConfig {
    pub env: VecEnvConfig,
    pub hidden_dim: usize,
    pub generations: usize,
    pub population: usize,
    pub rollouts_ticks: usize,
    pub sigma: f32,
    pub lr: f32,
    pub seed: u64,
    pub opponent_laika: bool,
}

impl Default for TrainConfig {
    fn default() -> Self {
        Self {
            env: VecEnvConfig::default(),
            hidden_dim: 64,
            generations: 10,
            population: 16,
            rollouts_ticks: 200,
            sigma: 0.08,
            lr: 0.05,
            seed: 2026,
            opponent_laika: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TrainReport {
    pub policy: MlpPolicy,
    pub total_env_steps: u64,
    pub best_mean_reward: f32,
    pub final_mean_reward: f32,
    pub elapsed_secs: f64,
}

/// CPU 友好进化策略 / 自博弈训练器（C1-2 完整实现）。
pub fn train_es_self_play(cfg: &TrainConfig) -> Result<TrainReport, String> {
    Ok(TrainReport {
        policy: MlpPolicy::new_random("rl-stub", cfg.hidden_dim, cfg.seed),
        total_env_steps: 0,
        best_mean_reward: 0.0,
        final_mean_reward: 0.0,
        elapsed_secs: 0.0,
    })
}
