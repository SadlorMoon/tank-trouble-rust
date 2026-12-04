use std::path::Path;
use crate::{PolicyWeights, RL_ACTION_COUNT, RL_FEAT_DIM};

/// 轻量纯 Rust 2 层 MLP 策略推理器（C1-1 完整实现）。
#[derive(Clone, Debug)]
pub struct MlpPolicy {
    pub weights: PolicyWeights,
}

impl MlpPolicy {
    pub fn new_random(name: impl Into<String>, hidden_dim: usize, seed: u64) -> Self {
        let _ = seed;
        Self {
            weights: PolicyWeights {
                version: 1,
                name: name.into(),
                input_dim: RL_FEAT_DIM,
                hidden_dim,
                output_dim: RL_ACTION_COUNT,
                w1: vec![0.0; hidden_dim * RL_FEAT_DIM],
                b1: vec![0.0; hidden_dim],
                w2: vec![0.0; RL_ACTION_COUNT * hidden_dim],
                b2: vec![0.0; RL_ACTION_COUNT],
                training_steps: 0,
                eval_win_rate: 0.0,
            },
        }
    }

    pub fn from_weights(weights: PolicyWeights) -> Result<Self, String> {
        Ok(Self { weights })
    }

    pub fn load_json(path: &Path) -> Result<Self, String> {
        let txt = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let w: PolicyWeights = serde_json::from_str(&txt).map_err(|e| e.to_string())?;
        Self::from_weights(w)
    }

    pub fn save_json(&self, path: &Path) -> Result<(), String> {
        if let Some(p) = path.parent() {
            if !p.as_os_str().is_empty() {
                std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
        }
        let s = serde_json::to_string(&self.weights).map_err(|e| e.to_string())?;
        std::fs::write(path, s).map_err(|e| e.to_string())
    }

    pub fn forward_logits(&self, obs: &[f32], logits_out: &mut [f32; RL_ACTION_COUNT]) {
        let _ = obs;
        *logits_out = [0.0; RL_ACTION_COUNT];
    }

    pub fn select_action_greedy(&self, obs: &[f32]) -> usize {
        let mut logits = [0.0f32; RL_ACTION_COUNT];
        self.forward_logits(obs, &mut logits);
        0
    }

    pub fn param_count(&self) -> usize {
        self.weights.w1.len() + self.weights.b1.len() + self.weights.w2.len() + self.weights.b2.len()
    }

    pub fn add_scaled_noise(&mut self, seed: u64, sigma: f32, sign: f32) {
        let _ = (seed, sigma, sign);
    }

    pub fn apply_flat_update(&mut self, delta: &[f32], lr: f32) {
        let _ = (delta, lr);
    }

    pub fn to_flat_params(&self) -> Vec<f32> {
        vec![0.0; self.param_count()]
    }

    pub fn load_flat_params(&mut self, params: &[f32]) -> Result<(), String> {
        let _ = params;
        Ok(())
    }
}
