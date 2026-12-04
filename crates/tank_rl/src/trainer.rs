//! CPU-friendly antithetic Evolution Strategies (ES) and self-play trainer for `tank_rl`.

use std::time::Instant;

use crate::{MlpPolicy, OpponentMode, VecEnv, VecEnvConfig, RL_FEAT_DIM};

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

/// Aggregated evaluation metrics returned by `evaluate_policy`.
#[derive(Clone, Copy, Debug, Default)]
pub struct EvalStats {
    pub mean_reward_per_env: f32,
    pub total_reward: f64,
    pub total_env_steps: u64,
    pub total_kills: u64,
    pub total_wins: u64,
    pub total_deaths: u64,
    pub total_dones: u64,
}

impl EvalStats {
    pub fn win_rate(&self) -> f32 {
        if self.total_dones > 0 {
            (self.total_wins as f32 / self.total_dones as f32).clamp(0.0, 1.0)
        } else {
            let denom = self.total_wins + self.total_deaths;
            if denom > 0 {
                (self.total_wins as f32 / denom as f32).clamp(0.0, 1.0)
            } else {
                0.0
            }
        }
    }
}

/// Per-generation training progress snapshot for CLI logging.
#[derive(Clone, Copy, Debug)]
pub struct GenProgress {
    pub generation: usize,
    pub total_generations: usize,
    pub gen_mean_reward: f32,
    pub base_mean_reward: f32,
    pub best_mean_reward: f32,
    pub base_win_rate: f32,
    pub total_env_steps: u64,
    pub elapsed_secs: f64,
}

#[inline]
fn mix_seed(base_seed: u64, generation: usize, candidate: usize) -> u64 {
    let mut x = base_seed
        ^ ((generation as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        ^ ((candidate as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9));
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Tie-aware centered rank normalization scaled to zero mean and unit std (or all zeros if constant).
pub fn centered_ranks(values: &[f32]) -> Vec<f32> {
    let n = values.len();
    if n <= 1 {
        return vec![0.0; n];
    }

    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        let va = if values[a].is_finite() {
            values[a]
        } else {
            f32::NEG_INFINITY
        };
        let vb = if values[b].is_finite() {
            values[b]
        } else {
            f32::NEG_INFINITY
        };
        va.total_cmp(&vb)
    });

    let mut ranks = vec![0.0f32; n];
    let mut i = 0usize;
    while i < n {
        let mut j = i + 1;
        let vi = values[order[i]];
        while j < n && (values[order[j]] - vi).abs() <= 1e-12 {
            j += 1;
        }
        let avg_rank = 0.5 * ((i + j - 1) as f32);
        for &idx in &order[i..j] {
            ranks[idx] = avg_rank;
        }
        i = j;
    }

    let denom = (n - 1) as f32;
    for r in &mut ranks {
        *r = (*r / denom) - 0.5;
    }

    let mean = ranks.iter().copied().sum::<f32>() / (n as f32);
    let var = ranks
        .iter()
        .map(|&r| {
            let d = r - mean;
            d * d
        })
        .sum::<f32>()
        / (n as f32);
    let std = var.sqrt();
    if std <= 1e-8 {
        return vec![0.0; n];
    }
    for r in &mut ranks {
        *r = (*r - mean) / std;
    }
    ranks
}

/// Evaluates `policy` greedily inside `env` for `ticks` vectorized steps.
pub fn evaluate_policy(
    policy: &MlpPolicy,
    env: &mut VecEnv,
    ticks: usize,
) -> Result<EvalStats, String> {
    let num_envs = env.config().num_envs;
    if num_envs == 0 {
        return Err("VecEnv num_envs must be > 0".to_string());
    }

    let mut obs = env.reset_all();
    let expected_obs_len = num_envs * RL_FEAT_DIM;
    if obs.len() < expected_obs_len {
        return Err(format!(
            "VecEnv reset_all returned {} floats, expected at least {}",
            obs.len(),
            expected_obs_len
        ));
    }

    let mut actions = vec![0usize; num_envs];
    let mut stats = EvalStats::default();

    for _ in 0..ticks {
        for (e, act) in actions.iter_mut().enumerate() {
            let start = e * RL_FEAT_DIM;
            let slice = &obs[start..start + RL_FEAT_DIM];
            *act = policy.select_action_greedy(slice);
        }

        let batch = env.step(&actions)?;
        if batch.obs.len() < expected_obs_len {
            return Err(format!(
                "VecEnv step returned {} obs floats, expected at least {}",
                batch.obs.len(),
                expected_obs_len
            ));
        }

        for &r in batch.rewards.iter().take(num_envs) {
            if r.is_finite() {
                stats.total_reward += f64::from(r);
            }
        }
        for &d in batch.dones.iter().take(num_envs) {
            if d {
                stats.total_dones += 1;
            }
        }
        stats.total_kills += u64::from(batch.total_kills);
        stats.total_wins += u64::from(batch.total_wins);
        stats.total_deaths += u64::from(batch.total_deaths);
        stats.total_env_steps += num_envs as u64;
        obs = batch.obs;
    }

    stats.mean_reward_per_env = (stats.total_reward / (num_envs as f64)) as f32;
    Ok(stats)
}

/// CPU-friendly antithetic Evolution Strategies / self-play trainer with a per-generation hook.
pub fn train_es_self_play_with_progress<F>(
    cfg: &TrainConfig,
    mut on_progress: F,
) -> Result<TrainReport, String>
where
    F: FnMut(GenProgress),
{
    if cfg.hidden_dim == 0 {
        return Err("TrainConfig.hidden_dim must be > 0".to_string());
    }
    if cfg.generations == 0 {
        return Err("TrainConfig.generations must be > 0".to_string());
    }
    if cfg.population == 0 {
        return Err("TrainConfig.population must be > 0".to_string());
    }
    if cfg.rollouts_ticks == 0 {
        return Err("TrainConfig.rollouts_ticks must be > 0".to_string());
    }
    if cfg.env.num_envs == 0 {
        return Err("TrainConfig.env.num_envs must be > 0".to_string());
    }
    if !cfg.sigma.is_finite() || cfg.sigma <= 0.0 {
        return Err("TrainConfig.sigma must be finite and > 0".to_string());
    }
    if !cfg.lr.is_finite() || cfg.lr < 0.0 {
        return Err("TrainConfig.lr must be finite and >= 0".to_string());
    }

    let start = Instant::now();
    let mut base = MlpPolicy::new_random("tank-es-policy", cfg.hidden_dim, cfg.seed);
    let init_opponent = if cfg.opponent_laika {
        OpponentMode::Laika
    } else {
        OpponentMode::SelfPlay(base.clone())
    };
    let mut vec_env = VecEnv::new(cfg.env, init_opponent)?;

    let param_count = base.param_count();
    let inv_two_sigma = 1.0 / (2.0 * cfg.sigma);
    let grad_scale = 1.0 / (2.0 * cfg.population as f32);

    let mut best_policy = base.clone();
    let mut best_mean_reward = f32::NEG_INFINITY;
    let mut best_win_rate = 0.0f32;
    let mut final_mean_reward = 0.0f32;
    let mut total_env_steps = 0u64;

    let mut noises: Vec<Vec<f32>> = vec![vec![0.0f32; param_count]; cfg.population];
    let mut returns: Vec<f32> = vec![0.0f32; cfg.population * 2];
    let mut grad: Vec<f32> = vec![0.0f32; param_count];

    for g in 0..cfg.generations {
        // Periodic self-play snapshot update when self-play mode is active.
        if !cfg.opponent_laika && g > 0 && g % 2 == 0 {
            vec_env.set_opponent(OpponentMode::SelfPlay(base.clone()));
        }

        let mut gen_reward_sum = 0.0f64;

        for i in 0..cfg.population {
            let cand_seed = mix_seed(cfg.seed, g, i);

            let mut cand_pos = base.clone();
            cand_pos.add_scaled_noise(cand_seed, cfg.sigma, 1.0);
            let mut cand_neg = base.clone();
            cand_neg.add_scaled_noise(cand_seed, cfg.sigma, -1.0);

            let stats_pos = evaluate_policy(&cand_pos, &mut vec_env, cfg.rollouts_ticks)?;
            let stats_neg = evaluate_policy(&cand_neg, &mut vec_env, cfg.rollouts_ticks)?;

            total_env_steps += stats_pos.total_env_steps + stats_neg.total_env_steps;
            returns[2 * i] = stats_pos.mean_reward_per_env;
            returns[2 * i + 1] = stats_neg.mean_reward_per_env;
            gen_reward_sum +=
                f64::from(stats_pos.mean_reward_per_env) + f64::from(stats_neg.mean_reward_per_env);

            if stats_pos.mean_reward_per_env > best_mean_reward {
                best_mean_reward = stats_pos.mean_reward_per_env;
                best_win_rate = stats_pos.win_rate();
                best_policy = cand_pos.clone();
            }
            if stats_neg.mean_reward_per_env > best_mean_reward {
                best_mean_reward = stats_neg.mean_reward_per_env;
                best_win_rate = stats_neg.win_rate();
                best_policy = cand_neg.clone();
            }

            // Reconstruct the exact unit noise vector epsilon = (theta+ - theta-) / (2*sigma).
            let pos_flat = cand_pos.to_flat_params();
            let neg_flat = cand_neg.to_flat_params();
            let eps = &mut noises[i];
            let n = eps.len().min(pos_flat.len()).min(neg_flat.len());
            for j in 0..n {
                eps[j] = (pos_flat[j] - neg_flat[j]) * inv_two_sigma;
            }
        }

        // Rank-normalize all 2 * population candidate returns and accumulate ES gradient.
        let shaped = centered_ranks(&returns);
        grad.fill(0.0);
        for (i, eps) in noises.iter().enumerate() {
            let diff = (shaped[2 * i] - shaped[2 * i + 1]) * grad_scale;
            if diff.abs() <= 1e-12 {
                continue;
            }
            for (g_val, &e_val) in grad.iter_mut().zip(eps.iter()) {
                *g_val += diff * e_val;
            }
        }
        for g_val in &mut grad {
            if !g_val.is_finite() {
                *g_val = 0.0;
            } else {
                *g_val = g_val.clamp(-5.0, 5.0);
            }
        }

        base.apply_flat_update(&grad, cfg.lr);

        // Evaluate the updated base policy and update best tracker / metadata.
        let base_stats = evaluate_policy(&base, &mut vec_env, cfg.rollouts_ticks)?;
        total_env_steps += base_stats.total_env_steps;
        final_mean_reward = base_stats.mean_reward_per_env;
        let base_win_rate = base_stats.win_rate();

        base.weights.training_steps = total_env_steps;
        base.weights.eval_win_rate = base_win_rate;

        if base_stats.mean_reward_per_env >= best_mean_reward {
            best_mean_reward = base_stats.mean_reward_per_env;
            best_win_rate = base_win_rate;
            best_policy = base.clone();
        }

        let gen_mean_reward = (gen_reward_sum / ((2 * cfg.population) as f64)) as f32;
        on_progress(GenProgress {
            generation: g + 1,
            total_generations: cfg.generations,
            gen_mean_reward,
            base_mean_reward: final_mean_reward,
            best_mean_reward,
            base_win_rate,
            total_env_steps,
            elapsed_secs: start.elapsed().as_secs_f64(),
        });
    }

    best_policy.weights.training_steps = total_env_steps;
    best_policy.weights.eval_win_rate = best_win_rate;

    Ok(TrainReport {
        policy: best_policy,
        total_env_steps,
        best_mean_reward,
        final_mean_reward,
        elapsed_secs: start.elapsed().as_secs_f64(),
    })
}

/// CPU-friendly antithetic Evolution Strategies / self-play trainer.
pub fn train_es_self_play(cfg: &TrainConfig) -> Result<TrainReport, String> {
    train_es_self_play_with_progress(cfg, |_| {})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PolicyWeights, RL_ACTION_COUNT, RL_FEAT_DIM};

    #[test]
    fn centered_ranks_handles_ties_and_order() {
        let constant = centered_ranks(&[1.5, 1.5, 1.5, 1.5]);
        assert!(constant.iter().all(|&v| v == 0.0));

        let ordered = centered_ranks(&[-2.0, 0.0, 5.0, 10.0]);
        assert_eq!(ordered.len(), 4);
        assert!(ordered[0] < ordered[1] && ordered[1] < ordered[2] && ordered[2] < ordered[3]);
        let mean = ordered.iter().copied().sum::<f32>() / 4.0;
        assert!(mean.abs() < 1e-5);
    }

    #[test]
    fn tiny_two_generation_es_run_updates_steps_and_exports_valid_json() {
        let mut env_cfg = VecEnvConfig::default();
        env_cfg.num_envs = 2;
        env_cfg.num_threads = 1;
        env_cfg.max_episode_ticks = 30;
        env_cfg.base_seed = 77;

        let cfg = TrainConfig {
            env: env_cfg,
            hidden_dim: 16,
            generations: 2,
            population: 2,
            rollouts_ticks: 8,
            sigma: 0.08,
            lr: 0.05,
            seed: 2026,
            opponent_laika: false,
        };

        let report = train_es_self_play(&cfg).expect("tiny ES training run succeeds");
        assert!(report.total_env_steps > 0);
        assert_eq!(report.policy.weights.training_steps, report.total_env_steps);
        assert!(report.best_mean_reward.is_finite());
        assert!(report.final_mean_reward.is_finite());
        assert!((0.0..=1.0).contains(&report.policy.weights.eval_win_rate));

        let json = serde_json::to_string(&report.policy.weights).expect("serialize weights");
        let parsed: PolicyWeights =
            serde_json::from_str(&json).expect("deserialize exported weights");
        assert_eq!(parsed.input_dim, RL_FEAT_DIM);
        assert_eq!(parsed.hidden_dim, 16);
        assert_eq!(parsed.output_dim, RL_ACTION_COUNT);
        assert_eq!(parsed.training_steps, report.total_env_steps);
        assert_eq!(parsed.w1.len(), 16 * RL_FEAT_DIM);
        assert_eq!(parsed.b1.len(), 16);
        assert_eq!(parsed.w2.len(), RL_ACTION_COUNT * 16);
        assert_eq!(parsed.b2.len(), RL_ACTION_COUNT);
    }
}
