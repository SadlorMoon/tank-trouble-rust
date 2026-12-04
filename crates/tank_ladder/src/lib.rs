//! TankTrouble AI 竞技场天梯排位、守门员试炼、镜像换边赛制与确定性 `.ttrep` 防作弊验真底座。

#![forbid(unsafe_code)]

pub mod rating;
pub mod schema;
pub mod tournament;
pub mod verify;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub use schema::{
    LadderSnapshot, MatchRecord, PlayerRating, ReplaySummary, TrackId, VerifiedReplayResult,
    VerifyReplayRequest, VerifyReplayResponse,
};

const MAX_RECENT_MATCHES: usize = 100;

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn pin_anchor_fields(player: &mut PlayerRating) {
    if player.is_anchor {
        player.rating = 1500.0;
        player.rd = 30.0;
        player.volatility = 0.04;
        player.os_mu = 25.0;
        player.os_sigma = 2.0;
        player.gatekeeper_passed = true;
    }
}

/// 天梯持久化存储：管理 4 条官方赛道的 Glicko-2 / OpenSkill 评分、守门员徽章与最近 100 场战绩。
#[derive(Clone, Debug)]
pub struct LadderStore {
    snapshot: LadderSnapshot,
    match_seq: u64,
}

impl Default for LadderStore {
    fn default() -> Self {
        Self::new_seeded()
    }
}

impl LadderStore {
    pub fn new_seeded() -> Self {
        let players = TrackId::ALL
            .into_iter()
            .map(PlayerRating::official_laika)
            .collect();
        let mut store = Self {
            snapshot: LadderSnapshot {
                version: 1,
                updated_unix: current_unix_secs(),
                players,
                recent_matches: Vec::new(),
            },
            match_seq: 0,
        };
        store.sort_players();
        store
    }

    pub fn load_or_default(path: &Path) -> Self {
        let loaded = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<LadderSnapshot>(&s).ok());
        match loaded {
            Some(snapshot) => {
                let match_seq = snapshot.recent_matches.len() as u64;
                let mut store = Self {
                    snapshot,
                    match_seq,
                };
                store.ensure_all_anchors();
                store.sort_players();
                store
            }
            None => Self::new_seeded(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(&self.snapshot)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, json)
    }

    pub fn snapshot(&self) -> &LadderSnapshot {
        &self.snapshot
    }

    /// 返回指定赛道按评分降序排列的选手列表。
    pub fn players_for_track(&self, track: TrackId) -> Vec<&PlayerRating> {
        self.snapshot
            .players
            .iter()
            .filter(|p| p.track == track)
            .collect()
    }

    /// 获取指定赛道选手的可变引用。
    pub fn player_mut(&mut self, track: TrackId, name: &str) -> Option<&mut PlayerRating> {
        self.snapshot
            .players
            .iter_mut()
            .find(|p| p.track == track && p.name == name)
    }

    /// 确保选手存在于指定赛道榜单并返回其索引。
    fn ensure_player_index(&mut self, track: TrackId, name: &str) -> usize {
        if let Some(idx) = self
            .snapshot
            .players
            .iter()
            .position(|p| p.track == track && p.name == name)
        {
            return idx;
        }
        let player = if name == PlayerRating::ANCHOR_NAME {
            PlayerRating::official_laika(track)
        } else {
            PlayerRating::new_player(name, track)
        };
        self.snapshot.players.push(player);
        self.snapshot.players.len() - 1
    }

    /// 标记指定选手在对应赛道已通过官方守门员试炼。
    pub fn mark_gatekeeper_passed(&mut self, track: TrackId, name: &str) -> bool {
        if let Some(p) = self.player_mut(track, name) {
            p.gatekeeper_passed = true;
            self.snapshot.updated_unix = current_unix_secs();
            true
        } else {
            false
        }
    }

    fn ensure_all_anchors(&mut self) {
        for track in TrackId::ALL {
            let idx = self.ensure_player_index(track, PlayerRating::ANCHOR_NAME);
            self.snapshot.players[idx].is_anchor = true;
            pin_anchor_fields(&mut self.snapshot.players[idx]);
        }
    }

    fn sort_players(&mut self) {
        self.snapshot.players.sort_by(|a, b| {
            b.rating
                .total_cmp(&a.rating)
                .then_with(|| b.wins.cmp(&a.wins))
                .then_with(|| a.name.cmp(&b.name))
        });
    }

    /// 结算一场已通过确定性验真的对局并写入天梯：
    /// - 1v1 与双边团队赛（2 支队伍）自动使用 Glicko-2；
    /// - 3..=16 人混战 FFA 自动使用 OpenSkill / Plackett-Luce；
    /// - 官方 Laika 锚点永不偏离 1500.0；
    /// - 自动更新胜/负/平场次、时间戳、榜单降序排序，并保留最近 100 场战绩。
    pub fn record_verified_replay(
        &mut self,
        track: TrackId,
        verified: &VerifiedReplayResult,
        replay_file: Option<String>,
    ) -> Result<MatchRecord, String> {
        if !verified.valid {
            return Err(format!("回放未通过验真: {}", verified.reason));
        }
        let n = verified.participants.len();
        if n < 2 {
            return Err(format!("至少需要 2 名参赛选手才能结算天梯（当前 {n} 名）"));
        }
        if verified.scores.len() != n {
            return Err(format!(
                "比分长度 ({}) 与参赛人数 ({n}) 不匹配",
                verified.scores.len()
            ));
        }

        // 确保所有参赛者都在该赛道榜单中
        let mut seat_indices = Vec::with_capacity(n);
        for name in &verified.participants {
            seat_indices.push(self.ensure_player_index(track, name));
        }

        // 检查是否存在重复选手名（如镜像自测 Laika vs Laika）
        let mut unique_check = BTreeSet::new();
        let all_distinct = seat_indices.iter().all(|&idx| unique_check.insert(idx));

        // 克隆赛前状态用于同步评分计算，避免借用冲突与顺序偏差
        let mut working: Vec<PlayerRating> = seat_indices
            .iter()
            .map(|&idx| self.snapshot.players[idx].clone())
            .collect();

        // 判断赛制：双边团队赛 / 1v1 / 多人 FFA
        let distinct_teams: Vec<u8> = {
            let mut set = BTreeSet::new();
            for t in verified.teams.iter().take(n).flatten() {
                set.insert(*t);
            }
            set.into_iter().collect()
        };

        let all_assigned_to_two_teams = distinct_teams.len() == 2
            && verified.teams.len() >= n
            && verified.teams.iter().take(n).all(Option::is_some);

        let mut seat_deltas = vec![0.0; n];
        // 每席位胜负状态：1 = 胜, 0 = 平, -1 = 负
        let mut seat_outcomes = vec![0i8; n];
        let mut winner_names: Vec<String> = Vec::new();

        if all_assigned_to_two_teams {
            // 双边团队赛 -> Glicko-2
            let team_a_id = distinct_teams[0];
            let team_b_id = distinct_teams[1];

            let mut team_a_seats = Vec::new();
            let mut team_b_seats = Vec::new();
            let mut score_a_max = 0u64;
            let mut score_b_max = 0u64;

            for i in 0..n {
                if verified.teams[i] == Some(team_a_id) {
                    team_a_seats.push(i);
                    score_a_max = score_a_max.max(verified.scores[i]);
                } else if verified.teams[i] == Some(team_b_id) {
                    team_b_seats.push(i);
                    score_b_max = score_b_max.max(verified.scores[i]);
                }
            }

            let match_score_a = if score_a_max > score_b_max {
                1.0
            } else if score_a_max < score_b_max {
                0.0
            } else {
                0.5
            };

            let mut refs_a: Vec<PlayerRating> =
                team_a_seats.iter().map(|&i| working[i].clone()).collect();
            let mut refs_b: Vec<PlayerRating> =
                team_b_seats.iter().map(|&i| working[i].clone()).collect();
            let mut mut_a: Vec<&mut PlayerRating> = refs_a.iter_mut().collect();
            let mut mut_b: Vec<&mut PlayerRating> = refs_b.iter_mut().collect();

            let (da, db) = rating::update_glicko2_teams(&mut mut_a, &mut mut_b, match_score_a);

            for ((&seat, updated), delta) in team_a_seats.iter().zip(refs_a).zip(da) {
                working[seat] = updated;
                seat_deltas[seat] = delta;
                seat_outcomes[seat] = if score_a_max > score_b_max {
                    1
                } else if score_a_max < score_b_max {
                    -1
                } else {
                    0
                };
                if seat_outcomes[seat] == 1 {
                    winner_names.push(verified.participants[seat].clone());
                }
            }
            for ((&seat, updated), delta) in team_b_seats.iter().zip(refs_b).zip(db) {
                working[seat] = updated;
                seat_deltas[seat] = delta;
                seat_outcomes[seat] = if score_b_max > score_a_max {
                    1
                } else if score_b_max < score_a_max {
                    -1
                } else {
                    0
                };
                if seat_outcomes[seat] == 1 {
                    winner_names.push(verified.participants[seat].clone());
                }
            }
        } else if n == 2 {
            // 1v1 -> Glicko-2
            let s0 = verified.scores[0];
            let s1 = verified.scores[1];
            let score_a = if s0 > s1 {
                1.0
            } else if s0 < s1 {
                0.0
            } else {
                0.5
            };
            let (left, right) = working.split_at_mut(1);
            let (da, db) = rating::update_glicko2_pair(&mut left[0], &mut right[0], score_a);
            seat_deltas[0] = da;
            seat_deltas[1] = db;
            if s0 > s1 {
                seat_outcomes[0] = 1;
                seat_outcomes[1] = -1;
                winner_names.push(verified.participants[0].clone());
            } else if s1 > s0 {
                seat_outcomes[0] = -1;
                seat_outcomes[1] = 1;
                winner_names.push(verified.participants[1].clone());
            } else {
                seat_outcomes[0] = 0;
                seat_outcomes[1] = 0;
            }
        } else {
            // 3..=16 人混战 FFA -> OpenSkill / Plackett-Luce
            let mut refs: Vec<&mut PlayerRating> = working.iter_mut().collect();
            seat_deltas = rating::update_openskill_ffa(&mut refs, &verified.scores);

            let max_score = verified.scores.iter().copied().max().unwrap_or(0);
            let min_score = verified.scores.iter().copied().min().unwrap_or(0);
            let all_tied = max_score == min_score;
            for i in 0..n {
                if all_tied {
                    seat_outcomes[i] = 0;
                } else if verified.scores[i] == max_score {
                    seat_outcomes[i] = 1;
                    winner_names.push(verified.participants[i].clone());
                } else {
                    seat_outcomes[i] = -1;
                }
            }
        }

        // 将更新后的评分与胜负场次写回榜单
        let mut rating_deltas = Vec::with_capacity(n);
        if all_distinct {
            for i in 0..n {
                let idx = seat_indices[i];
                let mut updated = working[i].clone();
                updated.matches = updated.matches.saturating_add(1);
                match seat_outcomes[i] {
                    1 => updated.wins = updated.wins.saturating_add(1),
                    -1 => updated.losses = updated.losses.saturating_add(1),
                    _ => updated.draws = updated.draws.saturating_add(1),
                }
                pin_anchor_fields(&mut updated);
                let applied_delta = if updated.is_anchor {
                    0.0
                } else {
                    seat_deltas[i]
                };
                self.snapshot.players[idx] = updated;
                rating_deltas.push((verified.participants[i].clone(), applied_delta));
            }
        } else {
            // 存在同选手自博弈时：不因左右互搏产生评分漂移，仅按唯一选手记录 1 场对局
            let mut grouped_outcomes: BTreeMap<usize, Vec<i8>> = BTreeMap::new();
            for i in 0..n {
                grouped_outcomes
                    .entry(seat_indices[i])
                    .or_default()
                    .push(seat_outcomes[i]);
                rating_deltas.push((verified.participants[i].clone(), 0.0));
            }
            for (idx, outs) in grouped_outcomes {
                let p = &mut self.snapshot.players[idx];
                p.matches = p.matches.saturating_add(1);
                let net: i32 = outs.iter().map(|&x| i32::from(x)).sum();
                if net > 0 {
                    p.wins = p.wins.saturating_add(1);
                } else if net < 0 {
                    p.losses = p.losses.saturating_add(1);
                } else {
                    p.draws = p.draws.saturating_add(1);
                }
                pin_anchor_fields(p);
            }
        }

        let now = current_unix_secs();
        self.match_seq = self.match_seq.saturating_add(1);
        let short_hash: String = verified.final_checksum.chars().take(8).collect();
        let id = format!("m-{now}-{}-{short_hash}", self.match_seq);

        let record = MatchRecord {
            id,
            track,
            timestamp_unix: now,
            participants: verified.participants.clone(),
            teams: verified.teams.clone(),
            scores: verified.scores.clone(),
            winner_names,
            total_ticks: verified.total_ticks,
            rounds: verified.rounds,
            verified_checksum: verified.final_checksum.clone(),
            replay_file,
            rating_deltas,
        };

        self.snapshot.updated_unix = now;
        self.snapshot.recent_matches.insert(0, record.clone());
        self.snapshot.recent_matches.truncate(MAX_RECENT_MATCHES);
        self.sort_players();

        Ok(record)
    }
}

/// 确定性 `.ttrep` 重放验真入口（委托至 `verify::verify_ttrep_replay`）。
pub fn verify_ttrep_replay(
    ttrep_text: &str,
    claimed_checksum: Option<&str>,
) -> VerifiedReplayResult {
    verify::verify_ttrep_replay(ttrep_text, claimed_checksum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rating::{update_glicko2_pair, update_openskill_ffa};
    use crate::tournament::{
        effective_delay_ticks, run_gatekeeper_trial, run_mirrored_duel, BotSpec,
        GatekeeperConfig, MirroredDuelConfig, HUMAN_AI_MIXED_MIN_DELAY_TICKS,
    };
    use crate::verify::format_arena_replay;
    use tank_ai::{LaikaBot, WorldThreats};
    use tank_arena::replay_io::ArenaReplay;
    use tank_core::{Battle, BattleOptions, MazeOptions, TankInput};

    #[test]
    fn glicko2_converges_and_pins_laika_anchor() {
        let mut challenger = PlayerRating::new_player("AlphaTank", TrackId::CodeBotFfa);
        let mut anchor = PlayerRating::official_laika(TrackId::CodeBotFfa);

        let initial_rd = challenger.rd;
        let (da, db) = update_glicko2_pair(&mut challenger, &mut anchor, 1.0);

        assert!(da > 0.0, "winner should gain rating, got {da}");
        assert_eq!(db, 0.0, "Laika anchor delta must be 0.0");
        assert!(challenger.rating > 1500.0);
        assert!(
            challenger.rd < initial_rd && challenger.rd >= 30.0 && challenger.rd <= 350.0,
            "RD should shrink within [30, 350], got {}",
            challenger.rd
        );
        assert_eq!(anchor.rating, 1500.0);
        assert_eq!(anchor.rd, 30.0);

        // 连续对阵普通选手：胜者涨分、败者扣分、双方 RD 持续收敛
        let mut bot_a = PlayerRating::new_player("BotA", TrackId::CodeBotFfa);
        let mut bot_b = PlayerRating::new_player("BotB", TrackId::CodeBotFfa);
        let mut prev_rd_a = bot_a.rd;
        for _ in 0..5 {
            let (d1, d2) = update_glicko2_pair(&mut bot_a, &mut bot_b, 1.0);
            assert!(d1 > 0.0);
            assert!(d2 < 0.0);
            assert!(bot_a.rd < prev_rd_a);
            prev_rd_a = bot_a.rd;
        }
        assert!(bot_a.rating > 1650.0);
        assert!(bot_b.rating < 1350.0);
        assert!(bot_a.rd >= 30.0 && bot_b.rd >= 30.0);
    }

    #[test]
    fn openskill_4p_ffa_ranking_and_ties() {
        // 严格名次：1st > 2nd > 3rd > 4th
        let mut p1 = PlayerRating::new_player("P1", TrackId::CodeBotFfa);
        let mut p2 = PlayerRating::new_player("P2", TrackId::CodeBotFfa);
        let mut p3 = PlayerRating::new_player("P3", TrackId::CodeBotFfa);
        let mut p4 = PlayerRating::new_player("P4", TrackId::CodeBotFfa);
        let init_sigma = p1.os_sigma;

        let deltas = {
            let mut refs = [&mut p1, &mut p2, &mut p3, &mut p4];
            update_openskill_ffa(&mut refs, &[5, 3, 2, 0])
        };

        assert!(deltas[0] > deltas[1], "1st delta > 2nd: {deltas:?}");
        assert!(deltas[1] > deltas[2], "2nd delta > 3rd: {deltas:?}");
        assert!(deltas[2] > deltas[3], "3rd delta > 4th: {deltas:?}");
        assert!(deltas[0] > 0.0);
        assert!(deltas[3] < 0.0);
        assert!(p1.os_sigma < init_sigma);
        assert!(p4.os_sigma < init_sigma);

        // 平局测试：第 2、3 名同分应获得完全一致的增量，且介于第 1 与第 4 名之间
        let mut t1 = PlayerRating::new_player("T1", TrackId::CodeBotFfa);
        let mut t2 = PlayerRating::new_player("T2", TrackId::CodeBotFfa);
        let mut t3 = PlayerRating::new_player("T3", TrackId::CodeBotFfa);
        let mut t4 = PlayerRating::new_player("T4", TrackId::CodeBotFfa);
        let tie_deltas = {
            let mut refs = [&mut t1, &mut t2, &mut t3, &mut t4];
            update_openskill_ffa(&mut refs, &[4, 2, 2, 0])
        };
        assert!((tie_deltas[1] - tie_deltas[2]).abs() < 1e-9);
        assert!(tie_deltas[0] > tie_deltas[1]);
        assert!(tie_deltas[2] > tie_deltas[3]);

        // 全员平局：同分选手变动为 0
        let mut e1 = PlayerRating::new_player("E1", TrackId::CodeBotFfa);
        let mut e2 = PlayerRating::new_player("E2", TrackId::CodeBotFfa);
        let mut e3 = PlayerRating::new_player("E3", TrackId::CodeBotFfa);
        let all_tie = {
            let mut refs = [&mut e1, &mut e2, &mut e3];
            update_openskill_ffa(&mut refs, &[1, 1, 1])
        };
        for d in all_tie {
            assert!(d.abs() < 1e-9, "equal tie should yield ~0 delta, got {d}");
        }

        // 锚点在 FFA 中同样不可变动
        let mut anchor = PlayerRating::official_laika(TrackId::CodeBotFfa);
        let mut f1 = PlayerRating::new_player("F1", TrackId::CodeBotFfa);
        let mut f2 = PlayerRating::new_player("F2", TrackId::CodeBotFfa);
        let anchor_deltas = {
            let mut refs = [&mut anchor, &mut f1, &mut f2];
            update_openskill_ffa(&mut refs, &[0, 3, 1])
        };
        assert_eq!(anchor_deltas[0], 0.0);
        assert_eq!(anchor.rating, 1500.0);
        assert_eq!(anchor.os_mu, 25.0);
    }

    #[test]
    fn ttrep_verifier_accepts_genuine_and_rejects_tampering() {
        let seed = 4242u64;
        let maze_opts = MazeOptions::for_arena(2);
        let battle_opts = BattleOptions::arena(2);
        let mut battle =
            Battle::new_random_round_with_options(2, battle_opts, Some(maze_opts), seed).unwrap();
        let mut bots = [
            LaikaBot::new(0, battle_opts.battle).with_round_start_pause(),
            LaikaBot::new(1, battle_opts.battle).with_round_start_pause(),
        ];
        let mut replay = ArenaReplay::new(
            seed,
            2,
            maze_opts,
            vec!["Alpha".to_string(), "Beta".to_string()],
        )
        .with_battle_options(&battle_opts);

        let mut world = WorldThreats::new();
        for _ in 0..200 {
            let snap = battle.snapshot();
            world.update(battle.maze(), &snap);
            let inputs = [
                bots[0].input_with_world(battle.maze(), &snap, &world),
                bots[1].input_with_world(battle.maze(), &snap, &world),
            ];
            replay.push_tick(&inputs);
            battle.step(&inputs).unwrap();
            if battle.round_number() > 1 {
                break;
            }
        }
        let expected_checksum = format!("{:016x}", battle.state_checksum());
        let ttrep = format_arena_replay(&replay, Some(&battle_opts), None);

        // 1. 真实回放 + 大写带 0x 前缀校验和 -> 通过
        let prefixed = format!("0X{}", expected_checksum.to_ascii_uppercase());
        let ok = verify_ttrep_replay(&ttrep, Some(&prefixed));
        assert!(ok.valid, "genuine replay must pass: {:?}", ok.reason);
        assert_eq!(ok.final_checksum, expected_checksum);
        assert_eq!(ok.tank_count, 2);
        assert_eq!(ok.participants, vec!["Alpha", "Beta"]);
        assert_eq!(ok.scores, battle.scores());

        // 2. 篡改 claimed_checksum -> 拒绝
        let bad_claim = verify_ttrep_replay(&ttrep, Some("deadbeefcafebabe"));
        assert!(!bad_claim.valid);
        assert!(bad_claim.reason.contains("不匹配") || bad_claim.reason.contains("篡改"));

        // 3. 篡改合法输入字节（把某个 tick 的输入翻转一位）+ 携带原校验和 -> 拒绝
        let hex_pos = ttrep.find("hex=").unwrap() + 4;
        let mut tampered_valid_byte = ttrep.clone().into_bytes();
        // 翻转第 20 个 hex 字符低位（保证仍是合法 0x00..=0x1f 输入掩码，但物理轨迹改变）
        let idx = hex_pos + 41;
        tampered_valid_byte[idx] = if tampered_valid_byte[idx] == b'0' {
            b'1'
        } else {
            b'0'
        };
        let tampered_str = String::from_utf8(tampered_valid_byte).unwrap();
        let rejected_flip = verify_ttrep_replay(&tampered_str, Some(&expected_checksum));
        assert!(!rejected_flip.valid, "tampered input byte must fail checksum");
        assert_ne!(rejected_flip.final_checksum, expected_checksum);

        // 4. 篡改非法高位输入字节（0xff）-> 即使不提供 claimed_checksum 也直接拒绝
        let mut tampered_high = ttrep.clone();
        tampered_high.replace_range(hex_pos..hex_pos + 2, "ff");
        let rejected_high = verify_ttrep_replay(&tampered_high, None);
        assert!(!rejected_high.valid);
    }

    #[test]
    fn mirrored_bo2_laika_vs_laika_deterministic_and_store_roundtrip() {
        // 验证 HumanAiMixed 自动强制 delay_ticks >= 4
        assert_eq!(
            effective_delay_ticks(TrackId::HumanAiMixed, 0),
            HUMAN_AI_MIXED_MIN_DELAY_TICKS
        );
        assert_eq!(effective_delay_ticks(TrackId::HumanAiMixed, 6), 6);
        assert_eq!(effective_delay_ticks(TrackId::CodeBotFfa, 0), 0);

        let cfg = MirroredDuelConfig {
            seat_a: BotSpec::laika("Laika-Challenger"),
            seat_b: BotSpec::official_laika(),
            pairs: 1, // BO2: 1 pair = 2 mirrored rounds
            base_seed: 2026,
            track: TrackId::HumanAiMixed,
            delay_ticks: 0,
            timeout_ms: 25,
        };

        let out1 = run_mirrored_duel(&cfg).expect("run mirrored BO2 #1");
        let out2 = run_mirrored_duel(&cfg).expect("run mirrored BO2 #2");

        // 严格确定性：两次运行必须得到完全一致的比分、帧数、回放与校验和
        assert_eq!(out1.delay_ticks, 4, "HumanAiMixed must enforce delay >= 4");
        assert_eq!(out1.rounds_played, 2);
        assert!(out1.verified.valid);
        assert_eq!(out1.wins_a, out2.wins_a);
        assert_eq!(out1.wins_b, out2.wins_b);
        assert_eq!(out1.draws, out2.draws);
        assert_eq!(out1.total_ticks, out2.total_ticks);
        assert_eq!(out1.verified.final_checksum, out2.verified.final_checksum);
        assert_eq!(out1.ttrep_text, out2.ttrep_text);

        // 镜像换边对称性校验：两个完全相同的 Laika 在同一 seed 互换先手，胜局数必然完全相等！
        assert_eq!(
            out1.wins_a, out1.wins_b,
            "identical Laika bots on mirrored seats must finish tied ({} vs {})",
            out1.wins_a, out1.wins_b
        );

        // 写入天梯并验证磁盘持久化往返
        let mut store = LadderStore::new_seeded();
        let rec = store
            .record_verified_replay(TrackId::HumanAiMixed, &out1.verified, Some("bo2.ttrep".into()))
            .expect("record verified replay");
        assert_eq!(rec.rounds, 2);
        assert_eq!(rec.verified_checksum, out1.verified.final_checksum);
        assert_eq!(store.snapshot().recent_matches.len(), 1);

        // 官方 Laika 锚点始终固定在 1500.0
        let anchor = store
            .snapshot()
            .players
            .iter()
            .find(|p| p.track == TrackId::HumanAiMixed && p.is_anchor)
            .expect("official anchor exists");
        assert_eq!(anchor.rating, 1500.0);
        assert_eq!(anchor.rd, 30.0);

        // 保存并重新加载
        let tmp_path = std::env::temp_dir().join("tank_ladder_b1_roundtrip_test.json");
        store.save(&tmp_path).expect("save store");
        let reloaded = LadderStore::load_or_default(&tmp_path);
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(reloaded.snapshot().recent_matches.len(), 1);
        assert_eq!(
            reloaded.snapshot().recent_matches[0].verified_checksum,
            out1.verified.final_checksum
        );
        assert_eq!(reloaded.snapshot().players.len(), store.snapshot().players.len());
        for (a, b) in reloaded
            .snapshot()
            .players
            .iter()
            .zip(store.snapshot().players.iter())
        {
            assert_eq!(a.name, b.name);
            assert_eq!(a.track, b.track);
            assert!((a.rating - b.rating).abs() < 1e-9);
            assert!((a.rd - b.rd).abs() < 1e-9);
            assert!((a.volatility - b.volatility).abs() < 1e-9);
            assert!((a.os_mu - b.os_mu).abs() < 1e-9);
            assert!((a.os_sigma - b.os_sigma).abs() < 1e-9);
            assert_eq!(a.matches, b.matches);
            assert_eq!(a.wins, b.wins);
            assert_eq!(a.losses, b.losses);
            assert_eq!(a.draws, b.draws);
            assert_eq!(a.gatekeeper_passed, b.gatekeeper_passed);
            assert_eq!(a.is_anchor, b.is_anchor);
        }

        // 验证 Gatekeeper 试炼能正常执行并标记 gatekeeper_passed（允许 min_wins = 0 验证通路）
        let mut gk_store = LadderStore::new_seeded();
        let gk_cfg = GatekeeperConfig {
            candidate: BotSpec::laika("SmartLaikaClone"),
            track: TrackId::CodeBotFfa,
            pairs: 1,
            base_seed: 2026,
            min_wins: 0,
            max_timeout_rate: 0.10,
            delay_ticks: 0,
            timeout_ms: 25,
            replay_file: None,
        };
        let gk_res = run_gatekeeper_trial(&mut gk_store, &gk_cfg).expect("gatekeeper trial");
        assert!(gk_res.passed, "expected pass: {}", gk_res.reason);
        assert!(gk_res.candidate_rating_after.gatekeeper_passed);
    }

    #[test]
    fn arena_replay_file_with_full_options_verifies_identically() {
        use tank_core::{MazeSymmetry, Point, TeamPing, TeamPingKind};

        let seed = 7777u64;
        let maze_opts = MazeOptions::for_arena(4);
        let mut opts = BattleOptions::arena(4);
        opts.teams[0] = Some(1);
        opts.teams[1] = Some(1);
        opts.teams[2] = Some(2);
        opts.teams[3] = Some(2);
        opts.lives_per_tank = 2;
        opts.symmetry = MazeSymmetry::MirrorX;
        opts.airdrop_enabled = true;
        opts.storm_start_tick = Some(250);
        opts.mine_limit_per_tank = Some(3);
        opts.mine_ttl_ticks = Some(200);

        let mut battle =
            Battle::new_random_round_with_options(4, opts, Some(maze_opts), seed).unwrap();
        let mut bots: Vec<LaikaBot> = (0..4)
            .map(|slot| LaikaBot::new(slot, opts.battle).with_round_start_pause())
            .collect();
        let mut replay = ArenaReplay::new(
            seed,
            4,
            maze_opts,
            vec!["R1".into(), "R2".into(), "B1".into(), "B2".into()],
        )
        .with_teams(&opts.teams[..4])
        .with_battle_options(&opts);
        replay.push_ping(
            0,
            TeamPing {
                sender: 0,
                team: 1,
                tick: 10,
                kind: TeamPingKind::HoldLine,
                position: Point::new(100.0, 100.0),
            },
        );

        let mut world = WorldThreats::new();
        for _ in 0..80 {
            let snap = battle.snapshot();
            world.update(battle.maze(), &snap);
            let inputs: Vec<TankInput> = bots
                .iter_mut()
                .map(|b| b.input_with_world(battle.maze(), &snap, &world))
                .collect();
            replay.push_tick(&inputs);
            battle.step(&inputs).unwrap();
        }
        let expected_checksum = format!("{:016x}", battle.state_checksum());

        let tmp = std::env::temp_dir().join("tank_ladder_arena_full_opts_test.ttrep");
        replay.save_to_file(&tmp).unwrap();
        let raw_text = std::fs::read_to_string(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);

        let verified = verify_ttrep_replay(&raw_text, Some(&expected_checksum));
        assert!(verified.valid, "ArenaReplay::save_to_file must verify cleanly: {}", verified.reason);
        assert_eq!(verified.final_checksum, expected_checksum);
        assert_eq!(verified.tank_count, 4);
        assert_eq!(verified.teams, vec![Some(1), Some(1), Some(2), Some(2)]);
        assert_eq!(verified.total_ticks, 80);
    }

    #[test]
    fn store_records_4p_ffa_via_openskill_and_sorts_descending() {
        let mut store = LadderStore::new_seeded();
        let verified_ffa = VerifiedReplayResult {
            valid: true,
            reason: "ok".into(),
            tank_count: 4,
            rounds: 6,
            total_ticks: 2400,
            participants: vec!["FfaA".into(), "FfaB".into(), "FfaC".into(), "FfaD".into()],
            teams: vec![None, None, None, None],
            scores: vec![4, 2, 1, 0],
            final_checksum: "fedcba9876543210".into(),
            claimed_checksum: None,
        };
        let rec = store
            .record_verified_replay(TrackId::CodeBotFfa, &verified_ffa, Some("ffa.ttrep".into()))
            .expect("record 4p FFA");
        assert_eq!(rec.winner_names, vec!["FfaA"]);
        assert_eq!(rec.rating_deltas.len(), 4);
        assert!(rec.rating_deltas[0].1 > rec.rating_deltas[1].1);
        assert!(rec.rating_deltas[1].1 > rec.rating_deltas[2].1);
        assert!(rec.rating_deltas[2].1 > rec.rating_deltas[3].1);

        let track_players = store.players_for_track(TrackId::CodeBotFfa);
        assert_eq!(track_players[0].name, "FfaA");
        assert_eq!(track_players.last().unwrap().name, "FfaD");
        for pair in track_players.windows(2) {
            assert!(pair[0].rating >= pair[1].rating);
        }
    }

    #[test]
    fn store_handles_team_glicko2_and_recent_matches_cap() {
        let mut store = LadderStore::new_seeded();
        let verified_team = VerifiedReplayResult {
            valid: true,
            reason: "ok".into(),
            tank_count: 4,
            rounds: 3,
            total_ticks: 900,
            participants: vec![
                "Red1".into(),
                "Red2".into(),
                "Blue1".into(),
                "Blue2".into(),
            ],
            teams: vec![Some(1), Some(1), Some(2), Some(2)],
            scores: vec![3, 3, 1, 1],
            final_checksum: "0123456789abcdef".into(),
            claimed_checksum: None,
        };

        let rec = store
            .record_verified_replay(TrackId::TeamArena, &verified_team, None)
            .expect("record 2v2");
        assert_eq!(rec.winner_names, vec!["Red1", "Red2"]);
        let red1 = store
            .snapshot()
            .players
            .iter()
            .find(|p| p.track == TrackId::TeamArena && p.name == "Red1")
            .unwrap();
        let blue1 = store
            .snapshot()
            .players
            .iter()
            .find(|p| p.track == TrackId::TeamArena && p.name == "Blue1")
            .unwrap();
        assert!(red1.rating > 1500.0);
        assert!(blue1.rating < 1500.0);
        assert_eq!(red1.wins, 1);
        assert_eq!(blue1.losses, 1);

        // 连续记录 105 场，验证 recent_matches 上限为 100
        for _ in 0..105 {
            store
                .record_verified_replay(TrackId::TeamArena, &verified_team, None)
                .unwrap();
        }
        assert_eq!(store.snapshot().recent_matches.len(), MAX_RECENT_MATCHES);
        // 榜单保持按 rating 降序排列
        for pair in store.snapshot().players.windows(2) {
            assert!(pair[0].rating >= pair[1].rating);
        }

        // 确保未使用的 TankInput 在测试模块无告警
        let _ = TankInput::default();
    }
}
