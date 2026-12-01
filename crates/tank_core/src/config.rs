//! 固定逻辑步长、迷宫画布尺寸和生成配置。

use crate::bullet::MAX_LIVE_BULLETS;

use std::time::Duration;

pub const TICK_HZ: u32 = 25;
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

/// 对战开始时确定的普通弹及驾驶规则。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BattleSettings {
    /// 每车普通活弹上限，最高为 5。零表示关闭普通弹发射。
    pub max_bullets: usize,
    /// 受阻时执行两轮左右与前后贴墙纠偏。
    pub use_smooth_collision: bool,
}

impl Default for BattleSettings {
    fn default() -> Self {
        Self {
            max_bullets: MAX_LIVE_BULLETS,
            use_smooth_collision: true,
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
}
