//! 固定逻辑步长、迷宫画布尺寸和生成配置。

use crate::bullet::{DEFAULT_LIVE_BULLETS, MAX_LIVE_BULLETS};
use crate::crate_pickup::MAX_CRATES;

use std::time::Duration;

pub const TICK_HZ: u32 = 25;
pub const TICK_MILLIS: u64 = 1_000 / TICK_HZ as u64;
pub const TICK_DURATION: Duration = Duration::from_millis(TICK_MILLIS);

pub const MOVIEWIDTH: u32 = 692;
pub const MOVIEHEIGHT: u32 = 480;
pub const HEIGHTTOBOTTOM: u32 = 80;
/// 内部数组与旧录像解码容量上限（保持 16 兼容历史测试与旧回放）。
pub const MAX_TANKS: usize = 16;
/// 正式玩法与联机/SDK 公开房间最大人数上限（与 `docs/DECISIONS.md` 一致）。
pub const MAX_PLAYABLE_TANKS: usize = 8;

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

impl MazeOptions {
    /// The "大迷宫" option. Up to four tanks keep the 10×7 grid; five or six tanks get 15×10
    /// and seven or eight get 18×12. Both match the 3:2 maze area of the battle screen, so
    /// the maze fills it on a 1080p screen (docs/八人局地图对比.md).
    pub const fn large_for(tank_count: usize) -> Self {
        let (width, height) = Self::large_dims(tank_count);
        Self { width, height, open_dead_ends: false }
    }

    /// Games with five or more tanks always get the large maze; the original random
    /// sizes are too cramped for them. Four or fewer use it only when the player asked.
    pub const fn uses_large(tank_count: usize, opted_in: bool) -> bool {
        opted_in || tank_count >= 5
    }

    /// The fixed maze for a game, or `None` for the original random size.
    pub const fn resolve(tank_count: usize, opted_in: bool) -> Option<Self> {
        if Self::uses_large(tank_count, opted_in) {
            Some(Self::large_for(tank_count))
        } else {
            None
        }
    }

    pub const fn large_dims(tank_count: usize) -> (u32, u32) {
        match tank_count {
            0..=4 => (10, 7),
            5..=6 => (15, 10),
            _ => (18, 12),
        }
    }

    /// The same resource envelope for live generation, recordings and correction snapshots.
    pub const fn supported_size(width: u32, height: u32) -> bool {
        width > 0 && height > 0 && width <= 256 && height <= 256 && width * height <= 4096
    }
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
    pub const MAX_LIMIT: usize = 10;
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

/// 带有道具箱规则的对战配置。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BattleOptions {
    pub battle: BattleSettings,
    pub crates: CrateSettings,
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
            assert_eq!(crates.max_crates(), 10);
            assert_eq!(crates.spawn_interval_multiplier(), expected);
        }
        assert_eq!(CrateSettings::new(0, 1.0).max_crates(), 0);
    }

    #[test]
    fn five_or_more_tanks_always_get_the_large_maze() {
        for n in 2..=4 {
            assert_eq!(MazeOptions::resolve(n, false), None);
            assert_eq!(MazeOptions::resolve(n, true), Some(MazeOptions::large_for(n)));
        }
        for n in 5..=8 {
            assert_eq!(MazeOptions::resolve(n, false), Some(MazeOptions::large_for(n)));
            assert_eq!(MazeOptions::resolve(n, true), Some(MazeOptions::large_for(n)));
        }
    }

    #[test]
    fn large_maze_grows_only_beyond_four_tanks() {
        for n in 1..=4 {
            assert_eq!(MazeOptions::large_dims(n), (10, 7));
        }
        for n in 5..=8 {
            assert_eq!(MazeOptions::large_dims(n), if n <= 6 { (15, 10) } else { (18, 12) });
            let o = MazeOptions::large_for(n);
            assert!(MazeOptions::supported_size(o.width, o.height) && !o.open_dead_ends);
        }
    }
}
