//! TankTrouble AI 竞技场天梯排位、守门员试炼、镜像换边赛制与确定性 `.ttrep` 防作弊验真底座。

#![forbid(unsafe_code)]

pub mod schema;

use std::path::Path;

pub use schema::{
    LadderSnapshot, MatchRecord, PlayerRating, ReplaySummary, TrackId, VerifiedReplayResult,
    VerifyReplayRequest, VerifyReplayResponse,
};

/// 天梯持久化存储（B1-1 将完善 Glicko-2 / OpenSkill 结算与完整文件持久化）。
#[derive(Clone, Debug)]
pub struct LadderStore {
    snapshot: LadderSnapshot,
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
        Self {
            snapshot: LadderSnapshot {
                version: 1,
                updated_unix: 0,
                players,
                recent_matches: Vec::new(),
            },
        }
    }

    pub fn load_or_default(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<LadderSnapshot>(&s).ok())
            .map(|snapshot| Self { snapshot })
            .unwrap_or_else(Self::new_seeded)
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

    pub fn record_verified_replay(
        &mut self,
        track: TrackId,
        verified: &VerifiedReplayResult,
        replay_file: Option<String>,
    ) -> Result<MatchRecord, String> {
        if !verified.valid {
            return Err(format!("回放未通过验真: {}", verified.reason));
        }
        let id = format!(
            "m-{}-{}",
            self.snapshot.recent_matches.len() + 1,
            &verified.final_checksum.chars().take(8).collect::<String>()
        );
        let record = MatchRecord {
            id,
            track,
            timestamp_unix: 0,
            participants: verified.participants.clone(),
            teams: verified.teams.clone(),
            scores: verified.scores.clone(),
            winner_names: Vec::new(),
            total_ticks: verified.total_ticks,
            rounds: verified.rounds,
            verified_checksum: verified.final_checksum.clone(),
            replay_file,
            rating_deltas: Vec::new(),
        };
        self.snapshot.recent_matches.insert(0, record.clone());
        Ok(record)
    }
}

/// 确定性重放验真入口（B1-1 完善完整 `tank_core` 逐帧校验）。
pub fn verify_ttrep_replay(
    ttrep_text: &str,
    claimed_checksum: Option<&str>,
) -> VerifiedReplayResult {
    let _ = (ttrep_text, claimed_checksum);
    VerifiedReplayResult {
        valid: false,
        reason: "stub (implemented in Wave B1-1)".to_string(),
        tank_count: 0,
        rounds: 0,
        total_ticks: 0,
        participants: Vec::new(),
        teams: Vec::new(),
        scores: Vec::new(),
        final_checksum: String::new(),
        claimed_checksum: claimed_checksum.map(str::to_string),
    }
}
