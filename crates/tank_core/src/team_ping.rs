//! 公开标准的队内战术信号（Team Ping）。
//!
//! 仅定义 5 种公开语义意图（不含私有自由字节载荷），供人类玩家、内置 `LaikaBot`
//! 以及跨电脑/跨作者的外部 SDK Bot 在全友伤团队对局中协同配合；
//! 信号严格按 `team` 隔离，敌方永不可见。

use crate::math::Point;
use crate::tank::TankId;

/// 标准队内战术信号类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamPingKind {
    /// 我正在追打/集火指定敌方槽位
    Focus { target: TankId },
    /// 我正在架设/瞄准某条枪线（队友尽量避让该射线通道）
    HoldLine,
    /// 我正前往拾取某位置道具箱（队友避免扎堆抢箱）
    TakeCrate,
    /// 我在此处埋设了地雷（含隐身雷，仅同队可见以提前绕行）
    MineWarning,
    /// 我正被火力逼退（队友让开后路或侧翼支援）
    Retreat,
}

impl TeamPingKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Focus { .. } => "focus",
            Self::HoldLine => "hold_line",
            Self::TakeCrate => "take_crate",
            Self::MineWarning => "mine_warning",
            Self::Retreat => "retreat",
        }
    }

    /// 标准有效时长（tick）：战术意图短时有效，地雷预警持续到回合结束或上限。
    pub const fn ttl_ticks(self) -> u64 {
        match self {
            Self::Focus { .. } | Self::TakeCrate => 40,
            Self::HoldLine | Self::Retreat => 25,
            Self::MineWarning => 500,
        }
    }
}

/// 一条已归属到指定队伍的队内战术信号。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeamPing {
    pub sender: TankId,
    pub team: u8,
    pub tick: u64,
    pub kind: TeamPingKind,
    pub position: Point,
}

/// 轻量化队内信号板：负责过期清理、去重更新与按队伍严格隔离。
#[derive(Clone, Debug, Default)]
pub struct TeamPingBoard {
    round: u64,
    pings: Vec<TeamPing>,
}

impl TeamPingBoard {
    const MAX_ACTIVE_PINGS: usize = 64;

    pub fn new() -> Self {
        Self::default()
    }

    /// 每 tick 同步当前回合号并清理已过期信号。
    pub fn sync(&mut self, round: u64, tick: u64) {
        if round != self.round {
            self.round = round;
            self.pings.clear();
            return;
        }
        self.pings
            .retain(|p| tick.saturating_sub(p.tick) <= p.kind.ttl_ticks());
    }

    /// 提交一条新信号：非 `MineWarning` 的同类意图会自动覆盖同一发送者的旧信号，避免刷屏。
    pub fn push(&mut self, ping: TeamPing) {
        if !matches!(ping.kind, TeamPingKind::MineWarning) {
            self.pings.retain(|p| {
                !(p.sender == ping.sender
                    && p.team == ping.team
                    && p.kind.as_str() == ping.kind.as_str())
            });
        } else {
            // 同一发送者在极近坐标重复报雷时去重
            let dup = self.pings.iter().any(|p| {
                p.sender == ping.sender
                    && p.team == ping.team
                    && matches!(p.kind, TeamPingKind::MineWarning)
                    && (p.position.x - ping.position.x).abs() < 4.0
                    && (p.position.y - ping.position.y).abs() < 4.0
            });
            if dup {
                return;
            }
        }
        if self.pings.len() >= Self::MAX_ACTIVE_PINGS {
            self.pings.remove(0);
        }
        self.pings.push(ping);
    }

    pub fn all(&self) -> &[TeamPing] {
        &self.pings
    }

    /// 仅返回指定队伍可见、且非接收者自己发出的活跃信号。
    pub fn visible_for(&self, team: Option<u8>, viewer: TankId) -> impl Iterator<Item = &TeamPing> {
        self.pings
            .iter()
            .filter(move |p| team.is_some_and(|t| t == p.team) && p.sender != viewer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_isolates_teams_dedups_intents_and_expires_on_round_change() {
        let mut board = TeamPingBoard::new();
        board.sync(1, 10);
        board.push(TeamPing {
            sender: 0,
            team: 1,
            tick: 10,
            kind: TeamPingKind::Focus { target: 4 },
            position: Point::new(100.0, 100.0),
        });
        board.push(TeamPing {
            sender: 0,
            team: 1,
            tick: 12,
            kind: TeamPingKind::Focus { target: 5 },
            position: Point::new(120.0, 100.0),
        });
        board.push(TeamPing {
            sender: 0,
            team: 1,
            tick: 12,
            kind: TeamPingKind::MineWarning,
            position: Point::new(50.0, 60.0),
        });

        // 同队队友 slot=1 可见最新的 Focus(5) 与 MineWarning；发送者 slot=0 与敌队 team=2 均不可见
        let ally_view: Vec<_> = board.visible_for(Some(1), 1).collect();
        assert_eq!(ally_view.len(), 2);
        assert!(ally_view
            .iter()
            .any(|p| p.kind == TeamPingKind::Focus { target: 5 }));
        assert_eq!(board.visible_for(Some(1), 0).count(), 0);
        assert_eq!(board.visible_for(Some(2), 4).count(), 0);
        assert_eq!(board.visible_for(None, 1).count(), 0);

        // 超过 Focus TTL(40) 后仅剩 MineWarning
        board.sync(1, 60);
        assert_eq!(board.visible_for(Some(1), 1).count(), 1);

        // 换回合清空
        board.sync(2, 61);
        assert!(board.all().is_empty());
    }
}
