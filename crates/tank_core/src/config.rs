//! 固定逻辑步长、迷宫画布尺寸和生成配置。

use crate::bullet::{DEFAULT_LIVE_BULLETS, MAX_LIVE_BULLETS};
use crate::crate_pickup::MAX_CRATES;

use std::time::Duration;

pub const TICK_HZ: u32 = 25;
pub const MAX_TANKS: usize = 16;
pub const TICK_MILLIS: u64 = 1_000 / TICK_HZ as u64;
pub const TICK_DURATION: Duration = Duration::from_millis(TICK_MILLIS);

pub const MOVIEWIDTH: u32 = 692;
pub const MOVIEHEIGHT: u32 = 480;
pub const HEIGHTTOBOTTOM: u32 = 80;

/// 每格的画布单位数。任一维为零时返回 `None`。
pub fn scale_for_grid(width: u32, height: u32) -> Option<f64> {
    if width == 0 || height == 0 {
        return None;
    }

    let usable_height = f64::from(MOVIEHEIGHT - HEIGHTTOBOTTOM);
    Some(
        (usable_height / (f64::from(height) + 0.125))
            .min(f64::from(MOVIEWIDTH) / (f64::from(width) + 0.125)),
    )
}

/// 一次生成使用的网格尺寸和开通回路的选项。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MazeOptions {
    pub width: u32,
    pub height: u32,
    /// 给剩余的死胡同增加出口。单行或单列两端无法增加出口。
    pub open_dead_ends: bool,
}

impl Default for MazeOptions {
    fn default() -> Self {
        Self {
            width: 11,
            height: 7,
            open_dead_ends: false,
        }
    }
}

impl MazeOptions {
    /// 按参赛人数自适应生成竞技场大地图，并自动打通死胡同避免冷场。
    pub const fn for_arena(tank_count: usize) -> Self {
        let (width, height) = if tank_count <= 3 {
            (8, 6)
        } else if tank_count <= 6 {
            (10, 7)
        } else if tank_count <= 10 {
            (12, 8)
        } else {
            (14, 10)
        };
        Self {
            width,
            height,
            open_dead_ends: true,
        }
    }
}

/// 对战开始时确定的普通弹及驾驶规则。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BattleSettings {
    /// 每车普通活弹上限，最高为 10。零表示关闭普通弹发射。
    pub max_bullets: usize,
    /// 受阻时执行两轮左右与前后贴墙纠偏。
    pub use_smooth_collision: bool,
}

impl Default for BattleSettings {
    fn default() -> Self {
        Self {
            max_bullets: DEFAULT_LIVE_BULLETS,
            use_smooth_collision: true,
        }
    }
}

impl BattleSettings {
    /// 扩展对战规则，同时保留现有结构体字面量和构造函数。
    pub const fn with_crates(self, crates: CrateSettings) -> BattleOptions {
        BattleOptions {
            battle: self,
            crates,
            rule_profile: RuleProfile::Classic4399,
            friendly_fire: FriendlyFirePolicy::Full,
            round_timeout_ticks: None,
            teams: [None; MAX_TANKS],
            lives_per_tank: 1,
            symmetry: MazeSymmetry::None,
            airdrop_enabled: false,
            storm_start_tick: None,
            mine_limit_per_tank: None,
            mine_ttl_ticks: None,
        }
    }

    pub(crate) fn bullet_limit(self) -> usize {
        self.max_bullets.min(MAX_LIVE_BULLETS)
    }
}

/// 道具箱上限和自动生成间隔。各回合沿用同一配置。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrateSettings {
    max_crates: usize,
    spawn_interval_multiplier: f64,
}

impl CrateSettings {
    pub const MAX_LIMIT: usize = 16;
    pub const MIN_INTERVAL_MULTIPLIER: f64 = 0.05;
    pub const MAX_INTERVAL_MULTIPLIER: f64 = 2.0;

    /// 箱数限制在 0..=10，零表示禁用生成。倍率限制在 0.05..=2.0，
    /// NaN 使用默认倍率 1.0。
    pub fn new(max_crates: usize, spawn_interval_multiplier: f64) -> Self {
        let spawn_interval_multiplier = if spawn_interval_multiplier.is_nan() {
            1.0
        } else {
            spawn_interval_multiplier
                .clamp(Self::MIN_INTERVAL_MULTIPLIER, Self::MAX_INTERVAL_MULTIPLIER)
        };
        Self {
            max_crates: max_crates.min(Self::MAX_LIMIT),
            spawn_interval_multiplier,
        }
    }

    pub const fn max_crates(self) -> usize {
        self.max_crates
    }

    pub const fn spawn_interval_multiplier(self) -> f64 {
        self.spawn_interval_multiplier
    }
}

impl Default for CrateSettings {
    fn default() -> Self {
        Self {
            max_crates: MAX_CRATES,
            spawn_interval_multiplier: 1.0,
        }
    }
}

/// 对战规则集：原版 4399 复刻或竞技场修复版。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RuleProfile {
    #[default]
    Classic4399,
    ArenaBalanced,
}

/// 友伤策略：竞技场默认全友伤。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FriendlyFirePolicy {
    #[default]
    Full,
    SelfOnly,
    Off,
}

/// 迷宫对称生成模式（默认 `None` 保持 4399 原版随机生成）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MazeSymmetry {
    #[default]
    None,
    /// 左右镜像对称（适合双边团队半区公平对抗）。
    MirrorX,
    /// 180° 中心点对称（适合双边公平对称竞技）。
    Point180,
}

/// 带有道具箱与竞技场规则的对战配置。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BattleOptions {
    pub battle: BattleSettings,
    pub crates: CrateSettings,
    pub rule_profile: RuleProfile,
    pub friendly_fire: FriendlyFirePolicy,
    pub round_timeout_ticks: Option<u32>,
    /// 可选队伍编排（None=自由混战，Some(1..=4)=红/蓝/绿/黄队）。留空表示全员混战。
    pub teams: [Option<u8>; MAX_TANKS],
    /// 每回合初始生命条数（1..=5，默认 1 条即原版一击淘汰；>1 启用安全点复活与 2s 无敌闪烁）。
    pub lives_per_tank: u8,
    /// 迷宫对称模式（默认 None 保持 4399 原版非对称迷宫）。
    pub symmetry: MazeSymmetry,
    /// 是否启用高价值空投箱（3 秒落点预告圈，可产出强力武器与装备）。
    pub airdrop_enabled: bool,
    /// 可选僵局缩圈毒雾起始 tick（None 表示关闭；Some(t) 表示回合进行 t tick 后安全区开始收缩）。
    pub storm_start_tick: Option<u32>,
    /// 单辆坦克场上同时存在地雷上限（None 表示原版不限；Some(n) 超限时自动清除最旧地雷）。
    pub mine_limit_per_tank: Option<u8>,
    /// 潜伏地雷自动过期寿命（None 表示原版永不过期；Some(t) 到期自动无害失效）。
    pub mine_ttl_ticks: Option<u32>,
}

impl Default for BattleOptions {
    fn default() -> Self {
        BattleSettings::default().with_crates(CrateSettings::default())
    }
}

impl BattleOptions {
    /// 竞技场默认配置：修复原版道具 Bug、默认全友伤、按人数扩充箱子上限、60 秒防僵局超时。
    pub fn arena(tank_count: usize) -> Self {
        let max_crates = tank_count.clamp(3, CrateSettings::MAX_LIMIT);
        Self {
            battle: BattleSettings::default(),
            crates: CrateSettings::new(max_crates, 0.75),
            rule_profile: RuleProfile::ArenaBalanced,
            friendly_fire: FriendlyFirePolicy::Full,
            round_timeout_ticks: Some(60 * TICK_HZ),
            teams: [None; MAX_TANKS],
            lives_per_tank: 1,
            symmetry: MazeSymmetry::None,
            airdrop_enabled: false,
            storm_start_tick: None,
            mine_limit_per_tank: None,
            mine_ttl_ticks: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_duration_matches_tick_rate() {
        assert_eq!(TICK_HZ, 25);
        assert_eq!(TICK_MILLIS, 40);
        assert_eq!(TICK_DURATION * TICK_HZ, Duration::from_secs(1));
    }

    #[test]
    fn scale_selects_the_limiting_axis() {
        assert_eq!(scale_for_grid(3, 3), Some(128.0));
        assert_eq!(scale_for_grid(12, 4), Some(5_536.0 / 97.0));
    }

    #[test]
    fn scale_rejects_empty_grids() {
        assert_eq!(scale_for_grid(0, 4), None);
        assert_eq!(scale_for_grid(4, 0), None);
        assert_eq!(scale_for_grid(0, 0), None);
    }

    #[test]
    fn crate_settings_have_legacy_defaults_and_normalize_menu_limits() {
        let defaults = BattleOptions::default();
        assert_eq!(defaults.battle.bullet_limit(), 5);
        assert!(defaults.battle.use_smooth_collision);
        assert_eq!(defaults.crates, CrateSettings::new(3, 1.0));
        for (input, expected) in [
            (f64::NEG_INFINITY, 0.05),
            (0.05, 0.05),
            (0.25, 0.25),
            (2.0, 2.0),
            (f64::INFINITY, 2.0),
            (f64::NAN, 1.0),
        ] {
            let crates = CrateSettings::new(usize::MAX, input);
            assert_eq!(crates.max_crates(), CrateSettings::MAX_LIMIT);
            assert_eq!(crates.spawn_interval_multiplier(), expected);
        }
        assert_eq!(CrateSettings::new(0, 1.0).max_crates(), 0);
    }
}
