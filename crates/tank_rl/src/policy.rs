//! 轻量纯 Rust 2 层 MLP 策略推理器与进化策略扰动/更新工具。
//!
//! 网络结构：`RL_FEAT_DIM (128) -> hidden_dim (tanh) -> RL_ACTION_COUNT (18)`。
//! 前向推理全程零堆分配，支持任意 `hidden_dim`（以 256 维栈分块累加），
//! 并在开发/发布模式下均保持亚 0.05 ms 级单步延迟。

use std::f64::consts::TAU;
use std::path::Path;

use crate::{PolicyWeights, RL_ACTION_COUNT, RL_FEAT_DIM};

const HIDDEN_TILE: usize = 256;

/// 确定性 SplitMix64 伪随机数流，用于 Xavier 初始化与进化策略对偶高斯扰动。
#[derive(Clone, Copy, Debug)]
struct SplitMix {
    state: u64,
    cached_gaussian: Option<f32>,
}

impl SplitMix {
    #[inline]
    fn new(seed: u64) -> Self {
        Self {
            state: seed,
            cached_gaussian: None,
        }
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 生成独立标准正态分布 `N(0, 1)` 样本（Box-Muller 变换，跨切片边界保持流一致）。
    #[inline]
    fn next_gaussian(&mut self) -> f32 {
        if let Some(z) = self.cached_gaussian.take() {
            return z;
        }
        const INV_2_53: f64 = 1.0 / ((1u64 << 53) as f64);
        // u1 严格落在 (0, 1) 内，避免 ln(0)
        let u1 = (((self.next_u64() >> 11) as f64) + 0.5) * INV_2_53;
        let u2 = ((self.next_u64() >> 11) as f64) * INV_2_53;
        let radius = (-2.0 * u1.ln()).sqrt();
        let angle = TAU * u2;
        self.cached_gaussian = Some((radius * angle.sin()) as f32);
        (radius * angle.cos()) as f32
    }
}

#[inline]
fn fill_gaussian(rng: &mut SplitMix, slice: &mut [f32], std_dev: f32) {
    for v in slice.iter_mut() {
        *v = rng.next_gaussian() * std_dev;
    }
}

#[inline]
fn add_gaussian(rng: &mut SplitMix, slice: &mut [f32], scale: f32) {
    for v in slice.iter_mut() {
        *v += rng.next_gaussian() * scale;
    }
}

#[inline(always)]
fn dot_128(row: &[f32; RL_FEAT_DIM], x: &[f32; RL_FEAT_DIM]) -> f32 {
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    let mut s3 = 0.0f32;
    let mut i = 0usize;
    while i < RL_FEAT_DIM {
        s0 += row[i] * x[i] + row[i + 4] * x[i + 4];
        s1 += row[i + 1] * x[i + 1] + row[i + 5] * x[i + 5];
        s2 += row[i + 2] * x[i + 2] + row[i + 6] * x[i + 6];
        s3 += row[i + 3] * x[i + 3] + row[i + 7] * x[i + 7];
        i += 8;
    }
    (s0 + s1) + (s2 + s3)
}

#[inline(always)]
fn dot_slice(a: &[f32], b: &[f32]) -> f32 {
    let len = a.len().min(b.len());
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    let mut s3 = 0.0f32;
    let mut i = 0usize;
    let limit = len & !3;
    while i < limit {
        s0 += a[i] * b[i];
        s1 += a[i + 1] * b[i + 1];
        s2 += a[i + 2] * b[i + 2];
        s3 += a[i + 3] * b[i + 3];
        i += 4;
    }
    let mut sum = (s0 + s1) + (s2 + s3);
    while i < len {
        sum += a[i] * b[i];
        i += 1;
    }
    sum
}

/// 轻量纯 Rust 2 层 MLP 策略推理器。
#[derive(Clone, Debug)]
pub struct MlpPolicy {
    pub weights: PolicyWeights,
}

impl MlpPolicy {
    /// 使用确定性 SplitMix64 Xavier 正态初始化构造 2 层 MLP 策略。
    pub fn new_random(name: impl Into<String>, hidden_dim: usize, seed: u64) -> Self {
        let hidden_dim = hidden_dim.max(1);
        let mut rng = SplitMix::new(seed);

        let std1 = (2.0 / (RL_FEAT_DIM + hidden_dim) as f64).sqrt() as f32;
        let std2 = (1.0 / (hidden_dim + RL_ACTION_COUNT) as f64).sqrt() as f32;

        let mut w1 = vec![0.0f32; hidden_dim * RL_FEAT_DIM];
        let b1 = vec![0.0f32; hidden_dim];
        let mut w2 = vec![0.0f32; RL_ACTION_COUNT * hidden_dim];
        let b2 = vec![0.0f32; RL_ACTION_COUNT];

        fill_gaussian(&mut rng, &mut w1, std1);
        fill_gaussian(&mut rng, &mut w2, std2);

        Self {
            weights: PolicyWeights {
                version: 1,
                name: name.into(),
                input_dim: RL_FEAT_DIM,
                hidden_dim,
                output_dim: RL_ACTION_COUNT,
                w1,
                b1,
                w2,
                b2,
                training_steps: 0,
                eval_win_rate: 0.0,
            },
        }
    }

    pub fn from_weights(weights: PolicyWeights) -> Result<Self, String> {
        if weights.input_dim != RL_FEAT_DIM {
            return Err(format!(
                "invalid input_dim {}, expected {}",
                weights.input_dim, RL_FEAT_DIM
            ));
        }
        if weights.output_dim != RL_ACTION_COUNT {
            return Err(format!(
                "invalid output_dim {}, expected {}",
                weights.output_dim, RL_ACTION_COUNT
            ));
        }
        if weights.hidden_dim == 0 {
            return Err("hidden_dim must be >= 1".to_string());
        }
        if weights.w1.len() != weights.hidden_dim * weights.input_dim {
            return Err(format!(
                "w1 length {} does not match hidden_dim * input_dim ({})",
                weights.w1.len(),
                weights.hidden_dim * weights.input_dim
            ));
        }
        if weights.b1.len() != weights.hidden_dim {
            return Err(format!(
                "b1 length {} does not match hidden_dim ({})",
                weights.b1.len(),
                weights.hidden_dim
            ));
        }
        if weights.w2.len() != weights.output_dim * weights.hidden_dim {
            return Err(format!(
                "w2 length {} does not match output_dim * hidden_dim ({})",
                weights.w2.len(),
                weights.output_dim * weights.hidden_dim
            ));
        }
        if weights.b2.len() != weights.output_dim {
            return Err(format!(
                "b2 length {} does not match output_dim ({})",
                weights.b2.len(),
                weights.output_dim
            ));
        }
        if !weights
            .w1
            .iter()
            .chain(weights.b1.iter())
            .chain(weights.w2.iter())
            .chain(weights.b2.iter())
            .all(|v| v.is_finite())
        {
            return Err("policy weights contain NaN or Inf".to_string());
        }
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

    /// 零堆分配前向推理：`tanh(W1 * obs + b1)` -> `W2 * h + b2`。
    pub fn forward_logits(&self, obs: &[f32], logits_out: &mut [f32; RL_ACTION_COUNT]) {
        let w = &self.weights;
        let hidden_dim = w.hidden_dim;
        if w.b2.len() >= RL_ACTION_COUNT {
            logits_out.copy_from_slice(&w.b2[..RL_ACTION_COUNT]);
        } else {
            *logits_out = [0.0; RL_ACTION_COUNT];
        }

        let obs_pad;
        let obs_arr: &[f32; RL_FEAT_DIM] = if obs.len() >= RL_FEAT_DIM {
            obs[..RL_FEAT_DIM]
                .try_into()
                .expect("slice length checked to be RL_FEAT_DIM")
        } else {
            let mut buf = [0.0f32; RL_FEAT_DIM];
            buf[..obs.len()].copy_from_slice(obs);
            obs_pad = buf;
            &obs_pad
        };

        let mut h_buf = [0.0f32; HIDDEN_TILE];
        let mut h_base = 0usize;
        while h_base < hidden_dim {
            let chunk = (hidden_dim - h_base).min(HIDDEN_TILE);
            for j in 0..chunk {
                let h_idx = h_base + j;
                let row_start = h_idx * RL_FEAT_DIM;
                let row: &[f32; RL_FEAT_DIM] = w.w1[row_start..row_start + RL_FEAT_DIM]
                    .try_into()
                    .expect("w1 row length is RL_FEAT_DIM");
                let pre = dot_128(row, obs_arr) + w.b1[h_idx];
                h_buf[j] = pre.tanh();
            }
            let h_slice = &h_buf[..chunk];
            for o in 0..RL_ACTION_COUNT {
                let w2_start = o * hidden_dim + h_base;
                logits_out[o] += dot_slice(&w.w2[w2_start..w2_start + chunk], h_slice);
            }
            h_base += chunk;
        }
    }

    /// 贪婪动作选择：`argmax(logits)`。
    pub fn select_action_greedy(&self, obs: &[f32]) -> usize {
        let mut logits = [0.0f32; RL_ACTION_COUNT];
        self.forward_logits(obs, &mut logits);
        let mut best_idx = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (i, &v) in logits.iter().enumerate() {
            if v.is_finite() && v > best_val {
                best_val = v;
                best_idx = i;
            }
        }
        best_idx
    }

    pub fn param_count(&self) -> usize {
        self.weights.w1.len()
            + self.weights.b1.len()
            + self.weights.w2.len()
            + self.weights.b2.len()
    }

    /// 使用确定性 SplitMix64 高斯（Box-Muller）对全量参数叠加对偶扰动 `sign * sigma * eps`。
    pub fn add_scaled_noise(&mut self, seed: u64, sigma: f32, sign: f32) {
        let scale = sigma * sign;
        if scale == 0.0 || !scale.is_finite() {
            return;
        }
        let mut rng = SplitMix::new(seed);
        add_gaussian(&mut rng, &mut self.weights.w1, scale);
        add_gaussian(&mut rng, &mut self.weights.b1, scale);
        add_gaussian(&mut rng, &mut self.weights.w2, scale);
        add_gaussian(&mut rng, &mut self.weights.b2, scale);
    }

    /// 与 [`add_scaled_noise`] 使用完全一致的确定性噪声序列，按权重 `coef` 累加到外部梯度缓冲 `acc`（供 ES 更新复用）。
    pub fn accumulate_noise_into(seed: u64, coef: f32, acc: &mut [f32]) {
        if coef == 0.0 || !coef.is_finite() {
            return;
        }
        let mut rng = SplitMix::new(seed);
        add_gaussian(&mut rng, acc, coef);
    }

    /// 按扁平参数顺序 `(w1, b1, w2, b2)` 应用梯度/增量更新：`param += lr * delta`。
    pub fn apply_flat_update(&mut self, delta: &[f32], lr: f32) {
        if lr == 0.0 || !lr.is_finite() {
            return;
        }
        let mut offset = 0usize;
        for slice in [
            self.weights.w1.as_mut_slice(),
            self.weights.b1.as_mut_slice(),
            self.weights.w2.as_mut_slice(),
            self.weights.b2.as_mut_slice(),
        ] {
            let take = slice.len().min(delta.len().saturating_sub(offset));
            for i in 0..take {
                let d = delta[offset + i];
                if d.is_finite() {
                    slice[i] += lr * d;
                }
            }
            offset += slice.len();
        }
    }

    /// 按 `(w1, b1, w2, b2)` 顺序导出扁平参数向量。
    pub fn to_flat_params(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.param_count());
        out.extend_from_slice(&self.weights.w1);
        out.extend_from_slice(&self.weights.b1);
        out.extend_from_slice(&self.weights.w2);
        out.extend_from_slice(&self.weights.b2);
        out
    }

    /// 按 `(w1, b1, w2, b2)` 顺序载入扁平参数向量。
    pub fn load_flat_params(&mut self, params: &[f32]) -> Result<(), String> {
        let expected = self.param_count();
        if params.len() != expected {
            return Err(format!(
                "param count mismatch: got {}, expected {}",
                params.len(),
                expected
            ));
        }
        if !params.iter().all(|v| v.is_finite()) {
            return Err("flat params contain NaN or Inf".to_string());
        }
        let mut offset = 0usize;
        for slice in [
            self.weights.w1.as_mut_slice(),
            self.weights.b1.as_mut_slice(),
            self.weights.w2.as_mut_slice(),
            self.weights.b2.as_mut_slice(),
        ] {
            let len = slice.len();
            slice.copy_from_slice(&params[offset..offset + len]);
            offset += len;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn policy_inference_speed_and_param_roundtrip() {
        let policy = MlpPolicy::new_random("bench-mlp", 64, 2026);
        let obs = [0.25f32; RL_FEAT_DIM];
        let mut logits = [0.0f32; RL_ACTION_COUNT];

        // 预热
        for _ in 0..50 {
            policy.forward_logits(&obs, &mut logits);
        }

        let iters = 1000usize;
        let t0 = Instant::now();
        let mut checksum = 0.0f32;
        for _ in 0..iters {
            policy.forward_logits(&obs, &mut logits);
            checksum += logits[0];
        }
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let avg_ms = elapsed_ms / iters as f64;
        println!(
            "[policy bench] hidden=64, {iters} passes in {elapsed_ms:.3} ms => {avg_ms:.5} ms/tick (checksum={checksum:.3})"
        );
        assert!(logits.iter().all(|v| v.is_finite()));
        assert!(
            avg_ms < 0.1,
            "expected < 0.1 ms/tick even in dev mode, got {avg_ms:.5} ms/tick"
        );

        let act = policy.select_action_greedy(&obs);
        assert!(act < RL_ACTION_COUNT);

        // 扁平参数导出/载入往返精确一致
        let flat = policy.to_flat_params();
        assert_eq!(flat.len(), policy.param_count());
        let mut reloaded = MlpPolicy::new_random("other", 64, 999);
        reloaded.load_flat_params(&flat).unwrap();
        assert_eq!(reloaded.to_flat_params(), flat);

        // JSON 持久化往返精确一致
        let tmp_path = std::env::temp_dir().join("tank_rl_policy_roundtrip_test.json");
        policy.save_json(&tmp_path).unwrap();
        let from_disk = MlpPolicy::load_json(&tmp_path).unwrap();
        let _ = std::fs::remove_file(&tmp_path);
        assert_eq!(policy.weights, from_disk.weights);

        // 对偶噪声扰动 + apply_flat_update 验证
        let mut p_plus = policy.clone();
        let mut p_minus = policy.clone();
        p_plus.add_scaled_noise(777, 0.05, 1.0);
        p_minus.add_scaled_noise(777, 0.05, -1.0);
        let base_flat = policy.to_flat_params();
        let plus_flat = p_plus.to_flat_params();
        let minus_flat = p_minus.to_flat_params();
        for i in 0..base_flat.len() {
            let mid = 0.5 * (plus_flat[i] + minus_flat[i]);
            assert!(
                (mid - base_flat[i]).abs() < 1e-5,
                "antithetic noise must cancel at index {i}"
            );
        }

        let mut updated = policy.clone();
        let delta = vec![0.5f32; updated.param_count()];
        updated.apply_flat_update(&delta, 0.1);
        let updated_flat = updated.to_flat_params();
        for i in 0..base_flat.len() {
            assert!((updated_flat[i] - (base_flat[i] + 0.05)).abs() < 1e-5);
        }
    }
}
