//! 无锁多线程并行 RL 批量模拟环境（`VecEnv`）。
//!
//! 每个 `SingleEnv` 完全独占自身的 `Battle`、`RenderSnapshot`、`WorldThreats`、`Vec<Hit>` 与
//! `LaikaBot` 实例；`VecEnv::step` 通过 `std::thread::scope` 将环境与输出扁平缓冲按不相交切片
//! 划分至工作线程，全程零锁、零互斥、零共享可变状态，且跨任意线程数 100% 比特级确定一致。

use tank_ai::{LaikaBot, WorldThreats};
use tank_core::det_math;
use tank_core::{
    Battle, BattleOptions, EquipmentKind, Hit, MazeOptions, Point, RenderSnapshot, RoundPhase,
    TankInput, WeaponKind, MAX_TANKS,
};

use crate::obs::encode_features_from_snapshot;
use crate::{
    decode_discrete_action, MlpPolicy, VecEnvConfig, VecStepBatch, RL_FEAT_DIM,
};

/// 对手控制模式：内置 Laika、镜像自博弈策略或静态靶机。
#[derive(Clone, Debug)]
pub enum OpponentMode {
    Laika,
    SelfPlay(MlpPolicy),
    Idle,
}

#[inline]
fn derive_env_seed(base_seed: u64, env_idx: usize, episode_idx: u64) -> u64 {
    let mut x = base_seed
        .wrapping_add((env_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(episode_idx.wrapping_mul(0xBF58_476D_1CE4_E5B9));
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn build_battle_options(cfg: &VecEnvConfig) -> (BattleOptions, Option<MazeOptions>) {
    let mut opts = if cfg.arena_balanced {
        BattleOptions::arena(cfg.tank_count)
    } else {
        BattleOptions::default()
    };
    opts.lives_per_tank = cfg.lives_per_tank.clamp(1, 5);
    opts.airdrop_enabled = cfg.airdrop_enabled;
    opts.storm_start_tick = cfg.storm_start_tick;
    if opts.round_timeout_ticks.is_some() {
        opts.round_timeout_ticks = Some(cfg.max_episode_ticks.max(1));
    }
    let maze_opts = if cfg.arena_balanced {
        Some(MazeOptions::for_arena(cfg.tank_count))
    } else {
        None
    };
    (opts, maze_opts)
}

fn nearest_enemy_distance(battle: &Battle) -> Option<f64> {
    let tanks = battle.tanks();
    let hero = tanks.first()?;
    if !hero.is_alive() {
        return None;
    }
    let hero_pos = hero.pose().position;
    let hero_team = battle.teams().first().copied().flatten();
    let mut best_d2 = f64::INFINITY;
    for other in tanks.iter().skip(1) {
        if !other.is_alive() {
            continue;
        }
        let other_team = battle.teams().get(other.id()).copied().flatten();
        if hero_team.is_some() && hero_team == other_team {
            continue;
        }
        let dx = other.pose().position.x - hero_pos.x;
        let dy = other.pose().position.y - hero_pos.y;
        let d2 = dx * dx + dy * dy;
        if d2 < best_d2 {
            best_d2 = d2;
        }
    }
    best_d2.is_finite().then(|| best_d2.sqrt())
}

struct SingleEnv {
    env_idx: usize,
    episode_idx: u64,
    battle: Battle,
    snapshot: RenderSnapshot,
    world_threats: WorldThreats,
    hits: Vec<Hit>,
    inputs: Vec<TankInput>,
    bots: Vec<LaikaBot>,
    opp_obs_buf: [f32; RL_FEAT_DIM],
    ep_ticks: u32,
    prev_pos: Point,
    prev_nearest_enemy_dist: Option<f64>,
    prev_weapon: WeaponKind,
    prev_equipment: Option<EquipmentKind>,
}

impl SingleEnv {
    fn new(config: &VecEnvConfig, env_idx: usize) -> Result<Self, String> {
        let seed = derive_env_seed(config.base_seed, env_idx, 0);
        let (battle_opts, maze_opts) = build_battle_options(config);
        let battle =
            Battle::new_random_round_with_options(config.tank_count, battle_opts, maze_opts, seed)
                .map_err(|e| format!("failed to create battle for env {env_idx}: {e}"))?;
        let snapshot = RenderSnapshot::capture_battle(&battle);
        let bots = (0..config.tank_count)
            .map(|slot| LaikaBot::new(slot, battle_opts.battle))
            .collect();
        let hero = &battle.tanks()[0];
        let prev_pos = hero.pose().position;
        let prev_weapon = hero.weapon();
        let prev_equipment = hero.equipment();
        let prev_nearest_enemy_dist = nearest_enemy_distance(&battle);

        Ok(Self {
            env_idx,
            episode_idx: 0,
            battle,
            snapshot,
            world_threats: WorldThreats::new(),
            hits: Vec::with_capacity(8),
            inputs: vec![TankInput::default(); config.tank_count],
            bots,
            opp_obs_buf: [0.0; RL_FEAT_DIM],
            ep_ticks: 0,
            prev_pos,
            prev_nearest_enemy_dist,
            prev_weapon,
            prev_equipment,
        })
    }

    fn reset_with_episode(&mut self, config: &VecEnvConfig, episode_idx: u64) -> Result<(), String> {
        self.episode_idx = episode_idx;
        let seed = derive_env_seed(config.base_seed, self.env_idx, episode_idx);
        let (battle_opts, maze_opts) = build_battle_options(config);
        self.battle =
            Battle::new_random_round_with_options(config.tank_count, battle_opts, maze_opts, seed)
                .map_err(|e| {
                    format!(
                        "failed to reset battle for env {} episode {}: {e}",
                        self.env_idx, episode_idx
                    )
                })?;
        self.battle.snapshot_into(&mut self.snapshot);
        self.hits.clear();
        for inp in &mut self.inputs {
            *inp = TankInput::default();
        }
        for (slot, bot) in self.bots.iter_mut().enumerate() {
            *bot = LaikaBot::new(slot, battle_opts.battle);
        }
        self.ep_ticks = 0;
        let hero = &self.battle.tanks()[0];
        self.prev_pos = hero.pose().position;
        self.prev_weapon = hero.weapon();
        self.prev_equipment = hero.equipment();
        self.prev_nearest_enemy_dist = nearest_enemy_distance(&self.battle);
        Ok(())
    }

    #[inline]
    fn encode_hero_obs(&self, max_episode_ticks: u32, out: &mut [f32]) {
        let progress = (self.ep_ticks as f32 / max_episode_ticks.max(1) as f32).clamp(0.0, 1.0);
        encode_features_from_snapshot(self.battle.maze(), &self.snapshot, 0, progress, out);
    }

    /// 推进单环境 1 个 tick，写入下一帧观测并按需自动重置回合。
    /// 返回 `(reward, done, kills, wins, deaths)`。
    fn step_one(
        &mut self,
        config: &VecEnvConfig,
        opponent: &OpponentMode,
        hero_action: usize,
        obs_out: &mut [f32],
    ) -> Result<(f32, bool, u32, u32, u32), String> {
        let tank_count = self.inputs.len();
        self.inputs[0] = decode_discrete_action(hero_action);

        // 1. 生成对手输入（复用已有 snapshot 与 WorldThreats，零多余分配）
        if tank_count > 1 {
            match opponent {
                OpponentMode::Idle => {
                    for inp in self.inputs.iter_mut().skip(1) {
                        *inp = TankInput::default();
                    }
                }
                OpponentMode::Laika => {
                    let maze = self.battle.maze();
                    let has_hidden_mine = self.snapshot.mines().iter().any(|m| m.opacity <= 0.0);
                    if has_hidden_mine {
                        let visible = self.snapshot.visible_for(None);
                        self.world_threats.update(maze, &visible);
                        for slot in 1..tank_count {
                            self.inputs[slot] =
                                self.bots[slot].input_with_world(maze, &visible, &self.world_threats);
                        }
                    } else {
                        self.world_threats.update(maze, &self.snapshot);
                        for slot in 1..tank_count {
                            self.inputs[slot] = self.bots[slot].input_with_world(
                                maze,
                                &self.snapshot,
                                &self.world_threats,
                            );
                        }
                    }
                }
                OpponentMode::SelfPlay(policy) => {
                    let maze = self.battle.maze();
                    let progress =
                        (self.ep_ticks as f32 / config.max_episode_ticks.max(1) as f32).clamp(0.0, 1.0);
                    for slot in 1..tank_count {
                        let alive = self
                            .snapshot
                            .tanks()
                            .get(slot)
                            .map_or(false, |t| t.alive);
                        if alive {
                            encode_features_from_snapshot(
                                maze,
                                &self.snapshot,
                                slot,
                                progress,
                                &mut self.opp_obs_buf,
                            );
                            let act = policy.select_action_greedy(&self.opp_obs_buf);
                            self.inputs[slot] = decode_discrete_action(act);
                        } else {
                            self.inputs[slot] = TankInput::default();
                        }
                    }
                }
            }
        }

        // 2. 步进确定性物理核心
        self.battle
            .step_into(&self.inputs, &mut self.hits)
            .map_err(|e| format!("battle step failed in env {}: {e}", self.env_idx))?;
        self.ep_ticks = self.ep_ticks.saturating_add(1);

        // 3. 奖励塑形与统计
        let rcfg = &config.reward;
        let mut reward = 0.0f32;
        let mut kills = 0u32;
        let mut wins = 0u32;
        let mut deaths = 0u32;

        let hero_team = self.battle.teams().first().copied().flatten();
        for hit in &self.hits {
            if hit.victim == 0 {
                deaths += 1;
                reward += rcfg.death_penalty;
            } else if hit.owner == 0 {
                let victim_team = self.battle.teams().get(hit.victim).copied().flatten();
                if hero_team.is_some() && hero_team == victim_team {
                    reward += rcfg.friendly_fire_penalty;
                } else {
                    kills += 1;
                    reward += rcfg.kill_enemy;
                }
            }
        }

        let hero = &self.battle.tanks()[0];
        let hero_alive = hero.is_alive();
        let hero_eliminated = !hero.has_remaining_presence();

        if hero_alive {
            let cur_weapon = hero.weapon();
            let cur_equip = hero.equipment();
            let picked_weapon = cur_weapon != WeaponKind::Bullet && cur_weapon != self.prev_weapon;
            let picked_equip = cur_equip.is_some() && cur_equip != self.prev_equipment;
            if picked_weapon || picked_equip {
                reward += rcfg.crate_pickup;
            }
            self.prev_weapon = cur_weapon;
            self.prev_equipment = cur_equip;

            let cur_pos = hero.pose().position;
            let scale = self.battle.maze().scale().max(1.0);
            reward += rcfg.survival_per_tick;

            let moved = det_math::hypot(cur_pos.x - self.prev_pos.x, cur_pos.y - self.prev_pos.y);
            if moved < 0.01 * scale {
                reward += rcfg.stall_penalty;
            }

            let cur_enemy_dist = nearest_enemy_distance(&self.battle);
            if let (Some(prev_d), Some(cur_d)) = (self.prev_nearest_enemy_dist, cur_enemy_dist) {
                let delta_norm = ((prev_d - cur_d) / scale).clamp(-0.5, 0.5) as f32;
                reward += delta_norm * rcfg.approach_enemy_scale;
            }
            self.prev_pos = cur_pos;
            self.prev_nearest_enemy_dist = cur_enemy_dist;
        }

        // 4. 判定回合结束与自动重置
        let phase_ended = !matches!(self.battle.phase(), RoundPhase::Playing);
        let all_enemies_eliminated = tank_count > 1
            && self.battle.tanks().iter().skip(1).all(|t| {
                let is_ally = hero_team.is_some()
                    && hero_team == self.battle.teams().get(t.id()).copied().flatten();
                is_ally || !t.has_remaining_presence()
            });
        let timeout = self.ep_ticks >= config.max_episode_ticks.max(1);
        let done = phase_ended || hero_eliminated || all_enemies_eliminated || timeout;

        if done && !hero_eliminated && all_enemies_eliminated {
            wins += 1;
            reward += rcfg.round_win;
        }

        if done {
            let next_ep = self.episode_idx.wrapping_add(1);
            self.reset_with_episode(config, next_ep)?;
        } else {
            self.battle.snapshot_into(&mut self.snapshot);
        }

        self.encode_hero_obs(config.max_episode_ticks, obs_out);
        Ok((reward, done, kills, wins, deaths))
    }
}

/// 多线程无锁并行 RL 环境容器。
pub struct VecEnv {
    config: VecEnvConfig,
    opponent: OpponentMode,
    envs: Vec<SingleEnv>,
}

impl VecEnv {
    pub fn new(config: VecEnvConfig, opponent: OpponentMode) -> Result<Self, String> {
        if config.num_envs == 0 {
            return Err("num_envs must be >= 1".to_string());
        }
        if !(1..=MAX_TANKS).contains(&config.tank_count) {
            return Err(format!(
                "tank_count must be in 1..={MAX_TANKS}, got {}",
                config.tank_count
            ));
        }
        let mut envs = Vec::with_capacity(config.num_envs);
        for env_idx in 0..config.num_envs {
            envs.push(SingleEnv::new(&config, env_idx)?);
        }
        Ok(Self {
            config,
            opponent,
            envs,
        })
    }

    pub fn config(&self) -> VecEnvConfig {
        self.config
    }

    pub fn set_opponent(&mut self, opponent: OpponentMode) {
        self.opponent = opponent;
    }

    /// 重置全部并行环境至各自第 0 局并返回扁平初始观测 `[num_envs * RL_FEAT_DIM]`。
    pub fn reset_all(&mut self) -> Vec<f32> {
        let n = self.config.num_envs;
        let mut obs = vec![0.0f32; n * RL_FEAT_DIM];
        let threads = self.config.num_threads.clamp(1, n);
        let cfg = self.config;

        if threads == 1 {
            for (i, env) in self.envs.iter_mut().enumerate() {
                let _ = env.reset_with_episode(&cfg, 0);
                env.encode_hero_obs(
                    cfg.max_episode_ticks,
                    &mut obs[i * RL_FEAT_DIM..(i + 1) * RL_FEAT_DIM],
                );
            }
            return obs;
        }

        let chunk_size = n.div_ceil(threads);
        std::thread::scope(|scope| {
            for (env_chunk, obs_chunk) in self
                .envs
                .chunks_mut(chunk_size)
                .zip(obs.chunks_mut(chunk_size * RL_FEAT_DIM))
            {
                scope.spawn(move || {
                    for (local_i, env) in env_chunk.iter_mut().enumerate() {
                        let _ = env.reset_with_episode(&cfg, 0);
                        env.encode_hero_obs(
                            cfg.max_episode_ticks,
                            &mut obs_chunk[local_i * RL_FEAT_DIM..(local_i + 1) * RL_FEAT_DIM],
                        );
                    }
                });
            }
        });
        obs
    }

    /// 使用新的 `base_seed` 重置全部并行环境并返回扁平初始观测（供训练器按代换种）。
    pub fn reset_all_with_seed(&mut self, base_seed: u64) -> Vec<f32> {
        self.config.base_seed = base_seed;
        self.reset_all()
    }

    /// 无锁并行推进全部环境 1 个 tick。
    pub fn step(&mut self, actions: &[usize]) -> Result<VecStepBatch, String> {
        let n = self.config.num_envs;
        if actions.len() != n {
            return Err(format!(
                "action count mismatch: expected {n}, got {}",
                actions.len()
            ));
        }

        let mut obs = vec![0.0f32; n * RL_FEAT_DIM];
        let mut rewards = vec![0.0f32; n];
        let mut dones = vec![false; n];
        let threads = self.config.num_threads.clamp(1, n);
        let cfg = self.config;
        let opp = &self.opponent;

        if threads == 1 {
            let mut total_kills = 0u32;
            let mut total_wins = 0u32;
            let mut total_deaths = 0u32;
            for i in 0..n {
                let (rew, done, k, w, d) = self.envs[i].step_one(
                    &cfg,
                    opp,
                    actions[i],
                    &mut obs[i * RL_FEAT_DIM..(i + 1) * RL_FEAT_DIM],
                )?;
                rewards[i] = rew;
                dones[i] = done;
                total_kills += k;
                total_wins += w;
                total_deaths += d;
            }
            return Ok(VecStepBatch {
                obs,
                rewards,
                dones,
                total_kills,
                total_wins,
                total_deaths,
            });
        }

        let chunk_size = n.div_ceil(threads);
        let mut total_kills = 0u32;
        let mut total_wins = 0u32;
        let mut total_deaths = 0u32;
        let mut first_err: Option<String> = None;

        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            let env_chunks = self.envs.chunks_mut(chunk_size);
            let act_chunks = actions.chunks(chunk_size);
            let obs_chunks = obs.chunks_mut(chunk_size * RL_FEAT_DIM);
            let rew_chunks = rewards.chunks_mut(chunk_size);
            let done_chunks = dones.chunks_mut(chunk_size);

            for ((((e_ch, a_ch), o_ch), r_ch), d_ch) in env_chunks
                .zip(act_chunks)
                .zip(obs_chunks)
                .zip(rew_chunks)
                .zip(done_chunks)
            {
                handles.push(scope.spawn(move || -> Result<(u32, u32, u32), String> {
                    let mut k_sum = 0u32;
                    let mut w_sum = 0u32;
                    let mut d_sum = 0u32;
                    for j in 0..e_ch.len() {
                        let (rew, done, k, w, d) = e_ch[j].step_one(
                            &cfg,
                            opp,
                            a_ch[j],
                            &mut o_ch[j * RL_FEAT_DIM..(j + 1) * RL_FEAT_DIM],
                        )?;
                        r_ch[j] = rew;
                        d_ch[j] = done;
                        k_sum += k;
                        w_sum += w;
                        d_sum += d;
                    }
                    Ok((k_sum, w_sum, d_sum))
                }));
            }

            for h in handles {
                match h.join() {
                    Ok(Ok((k, w, d))) => {
                        total_kills += k;
                        total_wins += w;
                        total_deaths += d;
                    }
                    Ok(Err(e)) => {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                    Err(_) => {
                        if first_err.is_none() {
                            first_err = Some("worker thread panicked in VecEnv::step".to_string());
                        }
                    }
                }
            }
        });

        if let Some(err) = first_err {
            return Err(err);
        }

        Ok(VecStepBatch {
            obs,
            rewards,
            dones,
            total_kills,
            total_wins,
            total_deaths,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn vec_env_parallel_determinism_1_vs_2_threads_and_throughput() {
        let mut cfg_1t = VecEnvConfig {
            num_envs: 16,
            tank_count: 2,
            num_threads: 1,
            max_episode_ticks: 80,
            base_seed: 202604,
            arena_balanced: true,
            lives_per_tank: 1,
            airdrop_enabled: true,
            storm_start_tick: Some(40),
            reward: Default::default(),
        };
        let mut cfg_2t = cfg_1t;
        cfg_2t.num_threads = 2;

        // 1. Laika 对手模式：1 线程 vs 2 线程 100% 比特一致
        let mut env1 = VecEnv::new(cfg_1t, OpponentMode::Laika).unwrap();
        let mut env2 = VecEnv::new(cfg_2t, OpponentMode::Laika).unwrap();
        let obs1_init = env1.reset_all();
        let obs2_init = env2.reset_all();
        assert_eq!(obs1_init, obs2_init, "initial obs must be bit-identical");

        let policy = MlpPolicy::new_random("hero-test", 64, 42);
        let mut cur_obs = obs1_init;
        let mut actions = vec![0usize; cfg_1t.num_envs];
        let mut any_done = false;
        let steps = 100usize;
        let t0 = Instant::now();
        for _ in 0..steps {
            for i in 0..cfg_1t.num_envs {
                actions[i] = policy.select_action_greedy(
                    &cur_obs[i * RL_FEAT_DIM..(i + 1) * RL_FEAT_DIM],
                );
            }
            let b1 = env1.step(&actions).unwrap();
            let b2 = env2.step(&actions).unwrap();
            assert_eq!(b1.obs, b2.obs, "obs must match across 1 vs 2 threads");
            assert_eq!(
                b1.rewards, b2.rewards,
                "rewards must match across 1 vs 2 threads"
            );
            assert_eq!(b1.dones, b2.dones, "dones must match across 1 vs 2 threads");
            assert_eq!(b1.total_kills, b2.total_kills);
            assert_eq!(b1.total_wins, b2.total_wins);
            assert_eq!(b1.total_deaths, b2.total_deaths);
            assert!(b1.obs.iter().all(|v| v.is_finite()));
            assert!(b1.rewards.iter().all(|v| v.is_finite()));
            if b1.dones.iter().any(|&d| d) {
                any_done = true;
            }
            cur_obs = b1.obs;
        }
        assert!(
            any_done,
            "at least one episode should complete and auto-reset within 100 ticks (max_episode_ticks=80)"
        );

        // 2. SelfPlay 对手模式：1 线程 vs 2 线程 100% 比特一致
        let opp_policy = MlpPolicy::new_random("opp-selfplay", 64, 99);
        env1.set_opponent(OpponentMode::SelfPlay(opp_policy.clone()));
        env2.set_opponent(OpponentMode::SelfPlay(opp_policy));
        let mut sp_obs = env1.reset_all();
        assert_eq!(sp_obs, env2.reset_all());
        for _ in 0..30 {
            for i in 0..cfg_1t.num_envs {
                actions[i] = policy.select_action_greedy(
                    &sp_obs[i * RL_FEAT_DIM..(i + 1) * RL_FEAT_DIM],
                );
            }
            let b1 = env1.step(&actions).unwrap();
            let b2 = env2.step(&actions).unwrap();
            assert_eq!(b1.obs, b2.obs);
            assert_eq!(b1.rewards, b2.rewards);
            assert_eq!(b1.dones, b2.dones);
            sp_obs = b1.obs;
        }

        // 3. 32 并行环境 2 线程吞吐实测（Idle & Laika & SelfPlay）
        let bench_steps = 120usize;
        cfg_1t.num_envs = 32;
        cfg_1t.num_threads = 2;

        let mut env_sp = VecEnv::new(cfg_1t, OpponentMode::SelfPlay(policy.clone())).unwrap();
        let mut obs_sp = env_sp.reset_all();
        let mut act32 = vec![0usize; 32];
        let tsp = Instant::now();
        for _ in 0..bench_steps {
            for i in 0..32 {
                act32[i] = policy.select_action_greedy(
                    &obs_sp[i * RL_FEAT_DIM..(i + 1) * RL_FEAT_DIM],
                );
            }
            obs_sp = env_sp.step(&act32).unwrap().obs;
        }
        let sp_sps = (32 * bench_steps) as f64 / tsp.elapsed().as_secs_f64();

        let mut env_idle = VecEnv::new(cfg_1t, OpponentMode::Idle).unwrap();
        let mut obs_idle = env_idle.reset_all();
        let tidle = Instant::now();
        for _ in 0..bench_steps {
            for i in 0..32 {
                act32[i] = policy.select_action_greedy(
                    &obs_idle[i * RL_FEAT_DIM..(i + 1) * RL_FEAT_DIM],
                );
            }
            obs_idle = env_idle.step(&act32).unwrap().obs;
        }
        let idle_sps = (32 * bench_steps) as f64 / tidle.elapsed().as_secs_f64();

        let mut env_laika = VecEnv::new(cfg_1t, OpponentMode::Laika).unwrap();
        let mut obs_laika = env_laika.reset_all();
        let tlaika = Instant::now();
        for _ in 0..bench_steps {
            for i in 0..32 {
                act32[i] = policy.select_action_greedy(
                    &obs_laika[i * RL_FEAT_DIM..(i + 1) * RL_FEAT_DIM],
                );
            }
            obs_laika = env_laika.step(&act32).unwrap().obs;
        }
        let laika_sps = (32 * bench_steps) as f64 / tlaika.elapsed().as_secs_f64();

        println!(
            "[VecEnv bench] 32 envs x 2 threads (dev build): Idle={idle_sps:.1} env_steps/s, SelfPlay={sp_sps:.1} env_steps/s, Laika={laika_sps:.1} env_steps/s (det_check_elapsed={:.2}s)",
            t0.elapsed().as_secs_f64()
        );
        assert!(idle_sps > 100.0);
        assert!(sp_sps > 100.0);
        assert!(laika_sps > 50.0);
    }
}
