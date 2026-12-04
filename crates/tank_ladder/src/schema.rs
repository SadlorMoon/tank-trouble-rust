//! 共享天梯赛道、选手评分、回放验真与 HTTP API 契约（Wave B0 锁定，供 tank_ladder / tank_server / web 共同遵守）。

use serde::{Deserialize, Serialize};

/// 官方 4 条天梯赛道。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrackId {
    /// 人类经典榜（4399 原版/竞技场人类对抗）
    ClassicHuman,
    /// 纯算法斗蛐蛐榜（1v1 与多人 FFA 离线/本地 Bot）
    CodeBotFfa,
    /// 拟人人机混战榜（强制拟人延迟 delay=4 / 160ms）
    HumanAiMixed,
    /// 团队协作榜（2v2~8v8，含人+Laika 双排与多 Bot 协作）
    TeamArena,
}

impl TrackId {
    pub const ALL: [Self; 4] = [
        Self::ClassicHuman,
        Self::CodeBotFfa,
        Self::HumanAiMixed,
        Self::TeamArena,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::ClassicHuman => "classic-human",
            Self::CodeBotFfa => "code-bot-ffa",
            Self::HumanAiMixed => "human-ai-mixed",
            Self::TeamArena => "team-arena",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::ClassicHuman => "人类经典榜",
            Self::CodeBotFfa => "纯算法斗蛐蛐榜",
            Self::HumanAiMixed => "拟人人机混战榜",
            Self::TeamArena => "团队协作榜",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "classic-human" | "classic_human" | "human" => Some(Self::ClassicHuman),
            "code-bot-ffa" | "code_bot_ffa" | "bot" | "ffa" => Some(Self::CodeBotFfa),
            "human-ai-mixed" | "human_ai_mixed" | "mixed" => Some(Self::HumanAiMixed),
            "team-arena" | "team_arena" | "team" => Some(Self::TeamArena),
            _ => None,
        }
    }
}

/// 单个选手在某条赛道上的评分状态（Glicko-2 与 OpenSkill 共用基础字段）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerRating {
    pub name: String,
    pub track: TrackId,
    /// Glicko-2 / 展示分（官方守门员 Laika 锚定 1500.0）。
    pub rating: f64,
    /// Glicko-2 评分不确定度 RD（初始 350.0，Laika 锚定 30.0）。
    pub rd: f64,
    /// Glicko-2 波动率 sigma（初始 0.06）。
    pub volatility: f64,
    /// OpenSkill (Plackett-Luce) mu（初始 25.0）。
    pub os_mu: f64,
    /// OpenSkill (Plackett-Luce) sigma（初始 8.333）。
    pub os_sigma: f64,
    pub matches: u32,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub gatekeeper_passed: bool,
    pub is_anchor: bool,
}

impl PlayerRating {
    pub const ANCHOR_NAME: &'static str = "Laika (Official 1500)";

    pub fn new_player(name: impl Into<String>, track: TrackId) -> Self {
        Self {
            name: name.into(),
            track,
            rating: 1500.0,
            rd: 220.0,
            volatility: 0.06,
            os_mu: 25.0,
            os_sigma: 25.0 / 3.0,
            matches: 0,
            wins: 0,
            losses: 0,
            draws: 0,
            gatekeeper_passed: false,
            is_anchor: false,
        }
    }

    pub fn official_laika(track: TrackId) -> Self {
        Self {
            name: Self::ANCHOR_NAME.to_string(),
            track,
            rating: 1500.0,
            rd: 30.0,
            volatility: 0.04,
            os_mu: 25.0,
            os_sigma: 2.0,
            matches: 0,
            wins: 0,
            losses: 0,
            draws: 0,
            gatekeeper_passed: true,
            is_anchor: true,
        }
    }
}

/// 一场已验证对局摘要，供天梯战绩与网页回放广场展示。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MatchRecord {
    pub id: String,
    pub track: TrackId,
    pub timestamp_unix: u64,
    pub participants: Vec<String>,
    pub teams: Vec<Option<u8>>,
    pub scores: Vec<u64>,
    pub winner_names: Vec<String>,
    pub total_ticks: usize,
    pub rounds: usize,
    pub verified_checksum: String,
    pub replay_file: Option<String>,
    pub rating_deltas: Vec<(String, f64)>,
}

/// 回放广场条目元数据。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplaySummary {
    pub id: String,
    pub filename: String,
    pub track: TrackId,
    pub participants: Vec<String>,
    pub scores: Vec<u64>,
    pub total_ticks: usize,
    pub verified_checksum: String,
    pub bytes: usize,
}

/// `GET /api/ladder` 返回的完整四赛道榜单快照。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LadderSnapshot {
    pub version: u32,
    pub updated_unix: u64,
    pub players: Vec<PlayerRating>,
    pub recent_matches: Vec<MatchRecord>,
}

/// 确定性 `.ttrep` 重放验真结果。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerifiedReplayResult {
    pub valid: bool,
    pub reason: String,
    pub tank_count: usize,
    pub rounds: usize,
    pub total_ticks: usize,
    pub participants: Vec<String>,
    pub teams: Vec<Option<u8>>,
    pub scores: Vec<u64>,
    pub final_checksum: String,
    pub claimed_checksum: Option<String>,
}

/// `POST /api/verify-replay` 请求体。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerifyReplayRequest {
    pub track: TrackId,
    pub ttrep_text: String,
    #[serde(default)]
    pub claimed_checksum: Option<String>,
    #[serde(default)]
    pub record_to_ladder: bool,
    #[serde(default)]
    pub replay_name: Option<String>,
}

/// `POST /api/verify-replay` 响应体。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerifyReplayResponse {
    pub verification: VerifiedReplayResult,
    pub recorded_match: Option<MatchRecord>,
    pub replay_id: Option<String>,
}
