//! 双轨评分引擎：
//! 1. Glicko-2（1v1 与双边团队赛）：完整规范实现（mu/phi 缩放 173.7178、g(phi)、E、Illinois 波动率迭代、RD 限幅 [30, 350]）。
//! 2. OpenSkill / Plackett-Luce（3..=16 人混战 FFA）：支持平局处理，按 `1500 + (os_mu - 25) * 40` 映射展示分。
//!
//! 官方守门员锚点（`is_anchor == true`）在任何对局中均永不改变其 1500.0 评分与 RD/Sigma。

use std::f64::consts::PI;

use crate::schema::PlayerRating;

/// Glicko-2 评分与内部量纲转换常量。
pub const GLICKO2_SCALE: f64 = 173.7178;
/// Glicko-2 系统波动率约束参数 tau。
pub const GLICKO2_TAU: f64 = 0.5;
/// Illinois 迭代收敛阈值。
const GLICKO2_EPSILON: f64 = 1e-6;
/// Glicko-2 RD 下限。
pub const GLICKO2_RD_MIN: f64 = 30.0;
/// Glicko-2 RD 上限。
pub const GLICKO2_RD_MAX: f64 = 350.0;

/// OpenSkill (Plackett-Luce) 默认超参数。
pub const OPENSKILL_MU_INIT: f64 = 25.0;
pub const OPENSKILL_SIGMA_INIT: f64 = 25.0 / 3.0;
pub const OPENSKILL_BETA: f64 = 25.0 / 6.0;
pub const OPENSKILL_TAU: f64 = 25.0 / 300.0;
pub const OPENSKILL_SIGMA_MIN: f64 = 1.0;
pub const OPENSKILL_SIGMA_MAX: f64 = 25.0 / 3.0;
pub const OPENSKILL_DISPLAY_SCALE: f64 = 40.0;

/// 将 OpenSkill `os_mu` 投影到以 1500.0 为基准的天梯展示分。
pub fn openskill_display_rating(os_mu: f64) -> f64 {
    1500.0 + (os_mu - OPENSKILL_MU_INIT) * OPENSKILL_DISPLAY_SCALE
}

/// Glicko-2 辅助函数 g(phi)。
pub fn glicko2_g(phi: f64) -> f64 {
    1.0 / (1.0 + 3.0 * phi * phi / (PI * PI)).sqrt()
}

/// Glicko-2 预期胜率 E(mu, mu_j, phi_j)。
pub fn glicko2_expected(mu: f64, mu_j: f64, phi_j: f64) -> f64 {
    1.0 / (1.0 + (-glicko2_g(phi_j) * (mu - mu_j)).exp())
}

/// 对单个选手按给定对手列表 `(opp_rating, opp_rd, actual_score)` 执行一次完整 Glicko-2 更新。
///
/// 返回本次展示分变化量 `delta = new_rating - old_rating`。
/// 若 `player.is_anchor == true`，保持锚点评分/RD/波动率不变并返回 `0.0`。
pub fn update_glicko2_player(player: &mut PlayerRating, opponents: &[(f64, f64, f64)]) -> f64 {
    if player.is_anchor || opponents.is_empty() {
        return 0.0;
    }

    let old_rating = player.rating;
    let mu = (player.rating - 1500.0) / GLICKO2_SCALE;
    let phi = player.rd.clamp(GLICKO2_RD_MIN, GLICKO2_RD_MAX) / GLICKO2_SCALE;
    let sigma = player.volatility.clamp(0.01, 0.25);

    let mut inv_v = 0.0;
    let mut score_sum = 0.0;

    for &(opp_rating, opp_rd, score) in opponents {
        let mu_j = (opp_rating - 1500.0) / GLICKO2_SCALE;
        let phi_j = opp_rd.clamp(GLICKO2_RD_MIN, GLICKO2_RD_MAX) / GLICKO2_SCALE;
        let g_j = glicko2_g(phi_j);
        let e_j = glicko2_expected(mu, mu_j, phi_j);
        let s_j = score.clamp(0.0, 1.0);

        inv_v += g_j * g_j * e_j * (1.0 - e_j);
        score_sum += g_j * (s_j - e_j);
    }

    if inv_v <= 1e-12 {
        return 0.0;
    }

    let v = 1.0 / inv_v;
    let delta = v * score_sum;

    // Step 5: Illinois 算法求新波动率 sigma'
    let a = (sigma * sigma).ln();
    let tau_sq = GLICKO2_TAU * GLICKO2_TAU;
    let phi_sq = phi * phi;
    let delta_sq = delta * delta;

    let f = |x: f64| -> f64 {
        let ex = x.exp();
        let denom = phi_sq + v + ex;
        (ex * (delta_sq - phi_sq - v - ex)) / (2.0 * denom * denom) - (x - a) / tau_sq
    };

    let mut big_a = a;
    let mut big_b = if delta_sq > phi_sq + v {
        (delta_sq - phi_sq - v).ln()
    } else {
        let mut k = 1.0_f64;
        while k < 1000.0 && f(a - k * GLICKO2_TAU) < 0.0 {
            k += 1.0;
        }
        a - k * GLICKO2_TAU
    };

    let mut f_a = f(big_a);
    let mut f_b = f(big_b);

    for _ in 0..200 {
        if (big_b - big_a).abs() <= GLICKO2_EPSILON {
            break;
        }
        let denom = f_b - f_a;
        if denom.abs() < 1e-15 {
            break;
        }
        let big_c = big_a + (big_a - big_b) * f_a / denom;
        let f_c = f(big_c);
        if f_c * f_b <= 0.0 {
            big_a = big_b;
            f_a = f_b;
        } else {
            f_a *= 0.5;
        }
        big_b = big_c;
        f_b = f_c;
    }

    let sigma_prime = (big_a / 2.0).exp().clamp(0.01, 0.25);

    // Step 6 & 7: 更新 phi* -> phi' 与 mu'
    let phi_star = (phi_sq + sigma_prime * sigma_prime).sqrt();
    let phi_prime = 1.0 / (1.0 / (phi_star * phi_star) + 1.0 / v).sqrt();
    let mu_prime = mu + phi_prime * phi_prime * score_sum;

    // Step 8: 映射回展示量纲并限幅 RD 到 [30, 350]
    let new_rating = 1500.0 + GLICKO2_SCALE * mu_prime;
    let new_rd = (GLICKO2_SCALE * phi_prime).clamp(GLICKO2_RD_MIN, GLICKO2_RD_MAX);

    player.rating = new_rating;
    player.rd = new_rd;
    player.volatility = sigma_prime;
    // 同步维护 OpenSkill 均值以便跨赛制展示连贯（不改变 sigma）
    player.os_mu = OPENSKILL_MU_INIT + (new_rating - 1500.0) / OPENSKILL_DISPLAY_SCALE;

    player.rating - old_rating
}

/// 1v1 双人 Glicko-2 同步更新。
///
/// `score_a`: A 相对 B 的赛果得分（`1.0` = A 胜，`0.5` = 平，`0.0` = B 胜）。
/// 返回 `(delta_a, delta_b)`；若任一方为官方锚点，其评分与 RD 保持不变且对应 delta 为 `0.0`。
pub fn update_glicko2_pair(
    a: &mut PlayerRating,
    b: &mut PlayerRating,
    score_a: f64,
) -> (f64, f64) {
    let sa = score_a.clamp(0.0, 1.0);
    let sb = 1.0 - sa;
    let snap_a = (a.rating, a.rd);
    let snap_b = (b.rating, b.rd);

    let delta_a = update_glicko2_player(a, &[(snap_b.0, snap_b.1, sa)]);
    let delta_b = update_glicko2_player(b, &[(snap_a.0, snap_a.1, sb)]);
    (delta_a, delta_b)
}

/// 双边团队赛（2v2..=8v8 或不对称团队）Glicko-2 同步更新。
///
/// 使用对方队伍的平均评分与均方根 RD 作为合成对手，逐员同步更新；
/// 队伍规模为 1v1 时与 `update_glicko2_pair` 数学完全一致。
pub fn update_glicko2_teams(
    team_a: &mut [&mut PlayerRating],
    team_b: &mut [&mut PlayerRating],
    score_a: f64,
) -> (Vec<f64>, Vec<f64>) {
    if team_a.is_empty() || team_b.is_empty() {
        return (vec![0.0; team_a.len()], vec![0.0; team_b.len()]);
    }
    let sa = score_a.clamp(0.0, 1.0);
    let sb = 1.0 - sa;

    let comp_a = composite_team_rating(team_a);
    let comp_b = composite_team_rating(team_b);

    let deltas_a = team_a
        .iter_mut()
        .map(|p| update_glicko2_player(p, &[(comp_b.0, comp_b.1, sa)]))
        .collect();
    let deltas_b = team_b
        .iter_mut()
        .map(|p| update_glicko2_player(p, &[(comp_a.0, comp_a.1, sb)]))
        .collect();
    (deltas_a, deltas_b)
}

fn composite_team_rating(team: &[&mut PlayerRating]) -> (f64, f64) {
    let n = team.len() as f64;
    let avg_rating = team.iter().map(|p| p.rating).sum::<f64>() / n;
    let rms_rd = (team.iter().map(|p| p.rd * p.rd).sum::<f64>() / n)
        .sqrt()
        .clamp(GLICKO2_RD_MIN, GLICKO2_RD_MAX);
    (avg_rating, rms_rd)
}

/// 根据最终得分计算多人混战名次（分数越高名次越靠前；同分共享相同名次，0 表示第 1 名）。
pub fn ranks_from_scores(scores: &[u64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len()).collect();
    order.sort_by(|&i, &j| scores[j].cmp(&scores[i]));

    let mut ranks = vec![0usize; scores.len()];
    let mut current_rank = 0usize;
    for (pos, &idx) in order.iter().enumerate() {
        if pos > 0 && scores[idx] < scores[order[pos - 1]] {
            current_rank = pos;
        }
        ranks[idx] = current_rank;
    }
    ranks
}

/// OpenSkill / Plackett-Luce（Weng-Lin 2011 + Breslow 平局梯度）多人 FFA 评分更新。
///
/// 输入 `players` 与对应最终回合得分 `scores`（长度相同，支持 2..=16 人，推荐 3..=16 人 FFA）。
/// 返回每位选手展示分的变化量 `Vec<f64>`；`is_anchor == true` 的官方守门员保持 1500.0 不变且 delta 为 `0.0`。
pub fn update_openskill_ffa(players: &mut [&mut PlayerRating], scores: &[u64]) -> Vec<f64> {
    let n = players.len();
    if n < 2 || scores.len() != n {
        return vec![0.0; n];
    }

    let ranks = ranks_from_scores(scores);

    // 预提取赛前参数并施加动力学增量 tau^2
    let mus: Vec<f64> = players.iter().map(|p| p.os_mu).collect();
    let sigma_sqs: Vec<f64> = players
        .iter()
        .map(|p| {
            let s = p.os_sigma.clamp(OPENSKILL_SIGMA_MIN, OPENSKILL_SIGMA_MAX);
            s * s + OPENSKILL_TAU * OPENSKILL_TAU
        })
        .collect();

    let beta_sq = OPENSKILL_BETA * OPENSKILL_BETA;
    let c = sigma_sqs.iter().map(|&s2| s2 + beta_sq).sum::<f64>().sqrt();
    if !c.is_finite() || c <= 1e-12 {
        return vec![0.0; n];
    }

    // 数值稳定化：减去最大 mu/c 避免 exp 溢出
    let scaled: Vec<f64> = mus.iter().map(|&m| m / c).collect();
    let max_scaled = scaled.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let exp_vals: Vec<f64> = scaled.iter().map(|&x| (x - max_scaled).exp()).collect();

    // 按名次分组（升序：第 1 名到最后一名）
    let mut distinct_ranks: Vec<usize> = ranks.clone();
    distinct_ranks.sort_unstable();
    distinct_ranks.dedup();

    // 预计算每个名次组的规模 a_g 与剩余池权重和 sum_{r: rank_r >= g} exp(mu_r / c)
    let mut group_sizes = Vec::with_capacity(distinct_ranks.len());
    let mut group_pool_sums = Vec::with_capacity(distinct_ranks.len());
    for &g_rank in &distinct_ranks {
        let mut size = 0usize;
        let mut pool_sum = 0.0;
        for i in 0..n {
            if ranks[i] == g_rank {
                size += 1;
            }
            if ranks[i] >= g_rank {
                pool_sum += exp_vals[i];
            }
        }
        group_sizes.push(size as f64);
        group_pool_sums.push(pool_sum.max(1e-30));
    }

    let mut deltas = vec![0.0; n];
    for i in 0..n {
        if players[i].is_anchor {
            deltas[i] = 0.0;
            continue;
        }

        let mut grad = 1.0; // 来自自身胜出项 +1
        let mut curv = 0.0;

        for (g_idx, &g_rank) in distinct_ranks.iter().enumerate() {
            if g_rank <= ranks[i] {
                let a_g = group_sizes[g_idx];
                let delta_ig = exp_vals[i] / group_pool_sums[g_idx];
                grad -= a_g * delta_ig;
                curv += a_g * delta_ig * (1.0 - delta_ig);
            }
        }

        let s2 = sigma_sqs[i];
        let gamma = s2.sqrt() / c;
        let omega = (s2 / c) * grad;
        let eta = (gamma * (s2 / (c * c)) * curv).clamp(0.0, 0.9999);

        let old_rating = players[i].rating;
        let new_mu = mus[i] + omega;
        let new_sigma = (s2 * (1.0 - eta))
            .sqrt()
            .clamp(OPENSKILL_SIGMA_MIN, OPENSKILL_SIGMA_MAX);
        let new_rating = openskill_display_rating(new_mu);

        players[i].os_mu = new_mu;
        players[i].os_sigma = new_sigma;
        players[i].rating = new_rating;
        // 按比例同步更新展示 RD，确保榜单不确定度随对局收敛
        players[i].rd = (new_sigma * OPENSKILL_DISPLAY_SCALE).clamp(GLICKO2_RD_MIN, GLICKO2_RD_MAX);

        deltas[i] = new_rating - old_rating;
    }

    deltas
}
