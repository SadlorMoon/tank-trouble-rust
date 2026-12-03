//! 统一局内菜单栏：集成「席位编排（2~16车自由混编）」、「对战与画面设置」、「键盘玩家任意改键」。

use minifb::Key;
use tank_core::MAX_TANKS;
use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};

use crate::input::key_name;
use crate::menus::MenuFont;
use tank_core::config::{MOVIEHEIGHT as HEIGHT, MOVIEWIDTH as WIDTH};

/// 单个坦克席位的控制者身份。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeatKind {
    /// 独立真人鼠标玩家（可与键盘玩家同局共存，严格受 10°/tick 限制）。
    HumanMouse,
    /// 真人键盘玩家（支持 3 套可自定义键位：0=键盘1，1=键盘2，2=键盘3）。
    HumanKeyboard(usize),
    /// 内置 Rust Laika AI。
    Laika,
    /// 内置示例 Python 猎手 Bot（bots/sample_hunter_bot.py）。
    PythonHunter,
    /// 内置示例 Python 躲弹 Bot（bots/sample_dodger_bot.py）。
    PythonDodger,
    /// 自定义外部战斗程序命令行。
    CustomBot(String),
}

impl SeatKind {
    pub fn parse_cli(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let lower = trimmed.to_ascii_lowercase();
        match lower.as_str() {
            "mouse" | "m" => Some(Self::HumanMouse),
            "kb1" | "p1" | "human" | "human1" => Some(Self::HumanKeyboard(0)),
            "kb2" | "p2" | "human2" => Some(Self::HumanKeyboard(1)),
            "kb3" | "p3" | "human3" => Some(Self::HumanKeyboard(2)),
            "laika" | "ai" => Some(Self::Laika),
            "hunter" | "py-hunter" | "python-hunter" => Some(Self::PythonHunter),
            "dodger" | "py-dodger" | "python-dodger" => Some(Self::PythonDodger),
            _ => trimmed
                .strip_prefix("bot:")
                .map(|cmd| Self::CustomBot(cmd.trim().to_string())),
        }
    }

    pub fn cycle_next(&self, custom_cmds: &[String]) -> Self {
        match self {
            Self::HumanMouse => Self::HumanKeyboard(0),
            Self::HumanKeyboard(0) => Self::HumanKeyboard(1),
            Self::HumanKeyboard(1) => Self::HumanKeyboard(2),
            Self::HumanKeyboard(_) => Self::Laika,
            Self::Laika => Self::PythonHunter,
            Self::PythonHunter => Self::PythonDodger,
            Self::PythonDodger => custom_cmds
                .first()
                .cloned()
                .map_or(Self::HumanMouse, Self::CustomBot),
            Self::CustomBot(cur) => {
                if let Some(pos) = custom_cmds.iter().position(|c| c == cur) {
                    if let Some(next) = custom_cmds.get(pos + 1) {
                        return Self::CustomBot(next.clone());
                    }
                }
                Self::HumanMouse
            }
        }
    }

    pub fn display_label(&self) -> &'static str {
        match self {
            Self::HumanMouse => "真人鼠标",
            Self::HumanKeyboard(0) => "键盘 P1",
            Self::HumanKeyboard(1) => "键盘 P2",
            Self::HumanKeyboard(_) => "键盘 P3",
            Self::Laika => "Laika AI",
            Self::PythonHunter => "Py 猎手",
            Self::PythonDodger => "Py 躲弹",
            Self::CustomBot(_) => "外部 Bot",
        }
    }

    pub fn hud_name(&self, slot: usize) -> String {
        match self {
            Self::HumanMouse => "鼠标玩家".to_string(),
            Self::HumanKeyboard(p) => format!("键盘P{}", p + 1),
            Self::Laika => format!("Laika-{}", slot + 1),
            Self::PythonHunter => format!("Py猎-{}", slot + 1),
            Self::PythonDodger => format!("Py躲-{}", slot + 1),
            Self::CustomBot(_) => format!("Ext-{}", slot + 1),
        }
    }

    pub fn python_cmd(&self) -> Option<String> {
        let py = if cfg!(target_os = "windows") {
            "python"
        } else {
            "python3"
        };
        match self {
            Self::PythonHunter => Some(format!("{py} bots/sample_hunter_bot.py")),
            Self::PythonDodger => Some(format!("{py} bots/sample_dodger_bot.py")),
            Self::CustomBot(cmd) => Some(cmd.clone()),
            _ => None,
        }
    }
}

/// 所有原本分散在键盘快捷键上的可调选项，统一收纳于菜单设置页。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaSettingsSnapshot {
    /// 0 = 60Hz插值, 1 = 120Hz插值, 2 = 25Hz原生
    pub pacing_idx: u8,
    pub skin_enabled: bool,
    pub show_trails: bool,
    pub muted: bool,
    pub randomized: bool,
    pub show_probes: bool,
    /// true = ArenaBalanced(全友伤), false = Classic4399
    pub arena_balanced: bool,
    /// 外部 Bot 观测延迟帧数（0 / 3 / 4）
    pub delay_ticks: usize,
}

impl Default for ArenaSettingsSnapshot {
    fn default() -> Self {
        Self {
            pacing_idx: 1,
            skin_enabled: true,
            show_trails: true,
            muted: false,
            randomized: false,
            show_probes: false,
            arena_balanced: true,
            delay_ticks: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTab {
    Seats,
    Settings,
    Keybinds,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnifiedMenuAction {
    None,
    Consumed,
    ApplySeatsAndStart,
    RestartRound,
    UpdateSettings(ArenaSettingsSnapshot),
    StartKeyCapture { profile: usize, action: usize },
    ResetKeybinds,
}

const SEAT_COLORS: [u32; 16] = [
    0xE61919, 0x19D919, 0x1A53FF, 0x626A78, 0xFF8C00, 0x00C8D7, 0x9B30E8, 0xE6B800, 0xF02492,
    0x17A6A6, 0x82D400, 0xF24E24, 0x4270F0, 0x2EC480, 0xDB1A47, 0x758A9E,
];

const ACTION_NAMES: [&str; 5] = ["前进", "后退", "左转", "右转", "开火"];

// 舞台逻辑坐标系（680 x 525）下的菜单几何常数
const TRIGGER_RECT: (f32, f32, f32, f32) = (10.0, 8.0, 74.0, 22.0);
const PANEL_X: f32 = 58.0;
const PANEL_Y: f32 = 34.0;
const PANEL_W: f32 = 564.0;
const PANEL_H: f32 = 448.0;

pub struct UnifiedMenuState {
    pub open: bool,
    pub tab: MenuTab,
    pub seats: Vec<SeatKind>,
    pub custom_bot_cmds: Vec<String>,
    pub settings: ArenaSettingsSnapshot,
    pub keybind_profile: usize,
    pub capturing: Option<(usize, usize)>,
}

impl UnifiedMenuState {
    pub fn new(seats: Vec<SeatKind>, custom_bot_cmds: Vec<String>, settings: ArenaSettingsSnapshot) -> Self {
        let seats = if seats.len() >= 2 {
            seats
        } else {
            vec![SeatKind::HumanKeyboard(0), SeatKind::Laika]
        };
        Self {
            open: false,
            tab: MenuTab::Seats,
            seats,
            custom_bot_cmds,
            settings,
            keybind_profile: 0,
            capturing: None,
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        if !self.open {
            self.capturing = None;
        }
    }

    pub fn click(&mut self, x: f32, y: f32) -> UnifiedMenuAction {
        // 1. 左上角常驻「菜单」触发按钮
        if hit(TRIGGER_RECT, x, y) {
            self.toggle();
            return UnifiedMenuAction::Consumed;
        }
        if !self.open {
            return UnifiedMenuAction::None;
        }
        // 点击遮罩外侧关闭菜单
        if !hit((PANEL_X, PANEL_Y, PANEL_W, PANEL_H), x, y) {
            self.open = false;
            self.capturing = None;
            return UnifiedMenuAction::Consumed;
        }

        // 2. 顶部 3 个标签页 + 右上角关闭按钮
        let tabs = [
            (MenuTab::Seats, (PANEL_X + 14.0, PANEL_Y + 12.0, 128.0, 28.0)),
            (MenuTab::Settings, (PANEL_X + 150.0, PANEL_Y + 12.0, 128.0, 28.0)),
            (MenuTab::Keybinds, (PANEL_X + 286.0, PANEL_Y + 12.0, 128.0, 28.0)),
        ];
        for (tab, rect) in tabs {
            if hit(rect, x, y) {
                self.tab = tab;
                self.capturing = None;
                return UnifiedMenuAction::Consumed;
            }
        }
        if hit((PANEL_X + PANEL_W - 76.0, PANEL_Y + 12.0, 62.0, 28.0), x, y) {
            self.open = false;
            self.capturing = None;
            return UnifiedMenuAction::Consumed;
        }

        match self.tab {
            MenuTab::Seats => self.click_seats_tab(x, y),
            MenuTab::Settings => self.click_settings_tab(x, y),
            MenuTab::Keybinds => self.click_keybinds_tab(x, y),
        }
    }

    fn click_seats_tab(&mut self, x: f32, y: f32) -> UnifiedMenuAction {
        // 快速预设行 (y = PANEL_Y + 52)
        let py = PANEL_Y + 52.0;
        type PresetFn = fn() -> Vec<SeatKind>;
        let presets: [(&str, PresetFn); 4] = [
            ("1P打AI", || vec![SeatKind::HumanKeyboard(0), SeatKind::Laika]),
            ("2P本地", || {
                vec![SeatKind::HumanKeyboard(0), SeatKind::HumanKeyboard(1)]
            }),
            ("8车AI混战", || {
                vec![
                    SeatKind::PythonHunter,
                    SeatKind::PythonDodger,
                    SeatKind::Laika,
                    SeatKind::Laika,
                    SeatKind::Laika,
                    SeatKind::Laika,
                    SeatKind::Laika,
                    SeatKind::Laika,
                ]
            }),
            ("鼠标+键盘+Py", || {
                vec![
                    SeatKind::HumanMouse,
                    SeatKind::HumanKeyboard(0),
                    SeatKind::PythonHunter,
                    SeatKind::PythonDodger,
                    SeatKind::Laika,
                    SeatKind::Laika,
                ]
            }),
        ];
        for (i, (_, builder)) in presets.iter().enumerate() {
            let rx = PANEL_X + 14.0 + i as f32 * 136.0;
            if hit((rx, py, 128.0, 24.0), x, y) {
                self.seats = builder();
                return UnifiedMenuAction::Consumed;
            }
        }

        // 席位数量增减行 (y = PANEL_Y + 84)
        let cy = PANEL_Y + 84.0;
        if hit((PANEL_X + 14.0, cy, 86.0, 24.0), x, y) && self.seats.len() > 2 {
            self.seats.pop();
            return UnifiedMenuAction::Consumed;
        }
        if hit((PANEL_X + 206.0, cy, 86.0, 24.0), x, y) && self.seats.len() < MAX_TANKS {
            self.seats.push(SeatKind::Laika);
            return UnifiedMenuAction::Consumed;
        }

        // 最多 16 个席位卡片（2 列 x 8 行）
        let grid_y = PANEL_Y + 116.0;
        for idx in 0..self.seats.len() {
            let col = idx / 8;
            let row = idx % 8;
            let cx = PANEL_X + 14.0 + col as f32 * 272.0;
            let cy = grid_y + row as f32 * 33.0;
            if hit((cx, cy, 264.0, 28.0), x, y) {
                self.seats[idx] = self.seats[idx].cycle_next(&self.custom_bot_cmds);
                return UnifiedMenuAction::Consumed;
            }
        }

        // 底部动作按钮
        let by = PANEL_Y + PANEL_H - 42.0;
        if hit((PANEL_X + 14.0, by, 178.0, 30.0), x, y) {
            self.open = false;
            return UnifiedMenuAction::ApplySeatsAndStart;
        }
        if hit((PANEL_X + 204.0, by, 130.0, 30.0), x, y) {
            self.open = false;
            return UnifiedMenuAction::RestartRound;
        }
        if hit((PANEL_X + PANEL_W - 134.0, by, 120.0, 30.0), x, y) {
            self.open = false;
            return UnifiedMenuAction::Consumed;
        }
        UnifiedMenuAction::Consumed
    }

    fn click_settings_tab(&mut self, x: f32, y: f32) -> UnifiedMenuAction {
        let start_y = PANEL_Y + 62.0;
        let row_h = 40.0;
        for row in 0..8usize {
            let ry = start_y + row as f32 * row_h;
            if hit((PANEL_X + 24.0, ry, PANEL_W - 48.0, 32.0), x, y) {
                match row {
                    0 => self.settings.pacing_idx = (self.settings.pacing_idx + 1) % 3,
                    1 => self.settings.skin_enabled = !self.settings.skin_enabled,
                    2 => self.settings.show_trails = !self.settings.show_trails,
                    3 => self.settings.muted = !self.settings.muted,
                    4 => self.settings.randomized = !self.settings.randomized,
                    5 => self.settings.show_probes = !self.settings.show_probes,
                    6 => self.settings.arena_balanced = !self.settings.arena_balanced,
                    7 => {
                        self.settings.delay_ticks = match self.settings.delay_ticks {
                            0 => 3,
                            3 => 4,
                            _ => 0,
                        };
                    }
                    _ => {}
                }
                return UnifiedMenuAction::UpdateSettings(self.settings);
            }
        }
        UnifiedMenuAction::Consumed
    }

    fn click_keybinds_tab(&mut self, x: f32, y: f32) -> UnifiedMenuAction {
        // 选择键盘配置 P1 / P2 / P3
        let py = PANEL_Y + 60.0;
        for p in 0..3usize {
            let rx = PANEL_X + 24.0 + p as f32 * 130.0;
            if hit((rx, py, 118.0, 28.0), x, y) {
                self.keybind_profile = p;
                self.capturing = None;
                return UnifiedMenuAction::Consumed;
            }
        }

        // 5 个动作行：点击进入改键监听
        let start_y = PANEL_Y + 108.0;
        for act in 0..5usize {
            let ry = start_y + act as f32 * 48.0;
            if hit((PANEL_X + 24.0, ry, PANEL_W - 48.0, 38.0), x, y) {
                self.capturing = Some((self.keybind_profile, act));
                return UnifiedMenuAction::StartKeyCapture {
                    profile: self.keybind_profile,
                    action: act,
                };
            }
        }

        // 恢复默认键位按钮
        let by = PANEL_Y + PANEL_H - 46.0;
        if hit((PANEL_X + 24.0, by, 150.0, 30.0), x, y) {
            self.capturing = None;
            return UnifiedMenuAction::ResetKeybinds;
        }
        UnifiedMenuAction::Consumed
    }

    pub fn draw(
        &self,
        pixmap: &mut Pixmap,
        font: &MenuFont,
        transform: Transform,
        player_keys: &[[Key; 5]; 3],
    ) {
        // 1. 常驻左上角「菜单」按钮
        fill_rect(
            pixmap,
            transform,
            TRIGGER_RECT,
            if self.open { 0x0284C7 } else { 0x1E293B },
            225,
        );
        fill_rect(
            pixmap,
            transform,
            (TRIGGER_RECT.0, TRIGGER_RECT.1, 3.0, TRIGGER_RECT.3),
            0x38BDF8,
            255,
        );
        font.draw_text(
            pixmap,
            transform,
            TRIGGER_RECT.0 + 10.0,
            TRIGGER_RECT.1 + 15.0,
            10.5,
            if self.open { "关闭菜单" } else { "菜单/设置" },
            0xF8FAFC,
            255,
        );

        if !self.open {
            return;
        }

        // 2. 全屏半透明遮罩 + 主面板底板
        fill_rect(
            pixmap,
            transform,
            (0.0, 0.0, WIDTH as f32, HEIGHT as f32),
            0x0B111A,
            175,
        );
        fill_rect(
            pixmap,
            transform,
            (PANEL_X - 1.5, PANEL_Y - 1.5, PANEL_W + 3.0, PANEL_H + 3.0),
            0x334155,
            255,
        );
        fill_rect(
            pixmap,
            transform,
            (PANEL_X, PANEL_Y, PANEL_W, PANEL_H),
            0x141C27,
            250,
        );

        // 3. 顶部标签页
        let tabs = [
            (MenuTab::Seats, "席位编排", PANEL_X + 14.0),
            (MenuTab::Settings, "对战设置", PANEL_X + 150.0),
            (MenuTab::Keybinds, "键盘改键", PANEL_X + 286.0),
        ];
        for (tab, label, tx) in tabs {
            let active = self.tab == tab;
            fill_rect(
                pixmap,
                transform,
                (tx, PANEL_Y + 12.0, 128.0, 28.0),
                if active { 0x0284C7 } else { 0x1E293B },
                255,
            );
            let w = font.text_width(label, 11.5);
            font.draw_text(
                pixmap,
                transform,
                tx + (128.0 - w) / 2.0,
                PANEL_Y + 30.5,
                11.5,
                label,
                if active { 0xFFFFFF } else { 0xCBD5E1 },
                255,
            );
        }
        // 关闭按钮
        let close_x = PANEL_X + PANEL_W - 76.0;
        fill_rect(pixmap, transform, (close_x, PANEL_Y + 12.0, 62.0, 28.0), 0x334155, 255);
        font.draw_text(
            pixmap,
            transform,
            close_x + 15.0,
            PANEL_Y + 30.0,
            11.0,
            "关闭",
            0xE2E8F0,
            255,
        );

        match self.tab {
            MenuTab::Seats => self.draw_seats_tab(pixmap, font, transform),
            MenuTab::Settings => self.draw_settings_tab(pixmap, font, transform),
            MenuTab::Keybinds => self.draw_keybinds_tab(pixmap, font, transform, player_keys),
        }
    }

    fn draw_seats_tab(&self, pixmap: &mut Pixmap, font: &MenuFont, transform: Transform) {
        let py = PANEL_Y + 52.0;
        for (i, label) in ["预设:1P打AI", "预设:2P本地", "预设:8车AI", "预设:鼠标+键盘+Py"]
            .iter()
            .enumerate()
        {
            let rx = PANEL_X + 14.0 + i as f32 * 136.0;
            fill_rect(pixmap, transform, (rx, py, 128.0, 24.0), 0x1E293B, 255);
            let w = font.text_width(label, 9.5);
            font.draw_text(
                pixmap,
                transform,
                rx + (128.0 - w) / 2.0,
                py + 16.0,
                9.5,
                label,
                0xCBD5E1,
                255,
            );
        }

        let cy = PANEL_Y + 84.0;
        fill_rect(pixmap, transform, (PANEL_X + 14.0, cy, 86.0, 24.0), 0x334155, 255);
        font.draw_text(pixmap, transform, PANEL_X + 32.0, cy + 16.0, 10.0, "- 减少", 0xF1F5F9, 255);

        let count_txt = format!("当前 {} 车", self.seats.len());
        font.draw_text(pixmap, transform, PANEL_X + 116.0, cy + 16.5, 11.0, &count_txt, 0x38BDF8, 255);

        fill_rect(pixmap, transform, (PANEL_X + 206.0, cy, 86.0, 24.0), 0x0369A1, 255);
        font.draw_text(pixmap, transform, PANEL_X + 224.0, cy + 16.0, 10.0, "+ 添加", 0xFFFFFF, 255);

        font.draw_text(
            pixmap,
            transform,
            PANEL_X + 306.0,
            cy + 16.0,
            9.5,
            "点击任意席位切换身份（支持自由混编）",
            0x94A3B8,
            255,
        );

        let grid_y = PANEL_Y + 116.0;
        for (idx, seat) in self.seats.iter().enumerate() {
            let col = idx / 8;
            let row = idx % 8;
            let cx = PANEL_X + 14.0 + col as f32 * 272.0;
            let ry = grid_y + row as f32 * 33.0;
            fill_rect(pixmap, transform, (cx, ry, 264.0, 28.0), 0x1E293B, 255);
            fill_rect(
                pixmap,
                transform,
                (cx, ry, 5.0, 28.0),
                SEAT_COLORS[idx % SEAT_COLORS.len()],
                255,
            );
            let left_label = format!("#{:02}", idx + 1);
            font.draw_text(pixmap, transform, cx + 12.0, ry + 18.0, 10.0, &left_label, 0x94A3B8, 255);
            font.draw_text(
                pixmap,
                transform,
                cx + 46.0,
                ry + 18.0,
                10.5,
                seat.display_label(),
                0xF8FAFC,
                255,
            );
            font.draw_text(pixmap, transform, cx + 196.0, ry + 18.0, 9.0, "点击切换 >", 0x38BDF8, 255);
        }

        let by = PANEL_Y + PANEL_H - 42.0;
        fill_rect(pixmap, transform, (PANEL_X + 14.0, by, 178.0, 30.0), 0x16A34A, 255);
        font.draw_text(pixmap, transform, PANEL_X + 44.0, by + 19.5, 11.5, "应用并开始新局", 0xFFFFFF, 255);

        fill_rect(pixmap, transform, (PANEL_X + 204.0, by, 130.0, 30.0), 0x334155, 255);
        font.draw_text(pixmap, transform, PANEL_X + 238.0, by + 19.5, 11.0, "重开本局", 0xF1F5F9, 255);

        fill_rect(pixmap, transform, (PANEL_X + PANEL_W - 134.0, by, 120.0, 30.0), 0x1E293B, 255);
        font.draw_text(
            pixmap,
            transform,
            PANEL_X + PANEL_W - 102.0,
            by + 19.5,
            11.0,
            "返回对局",
            0xCBD5E1,
            255,
        );
    }

    fn draw_settings_tab(&self, pixmap: &mut Pixmap, font: &MenuFont, transform: Transform) {
        let s = self.settings;
        let rows: [(&str, &str); 8] = [
            (
                "渲染帧率（插值平滑度）",
                match s.pacing_idx {
                    0 => "60Hz 插值",
                    1 => "120Hz 插值",
                    _ => "25Hz 原生",
                },
            ),
            ("画面皮肤风格", if s.skin_enabled { "原版贴图" } else { "矢量渲染" }),
            ("全飞行物反弹轨迹尾迹", if s.show_trails { "开启" } else { "关闭" }),
            ("游戏音效", if s.muted { "静音" } else { "开启" }),
            ("随机道具乱斗开局", if s.randomized { "开启" } else { "关闭" }),
            ("物理碰撞探针显示", if s.show_probes { "显示" } else { "隐藏" }),
            (
                "核心规则模式",
                if s.arena_balanced {
                    "竞技场平衡(全友伤)"
                } else {
                    "经典4399复刻"
                },
            ),
            (
                "外部 AI 反应延迟",
                match s.delay_ticks {
                    0 => "0帧 (0ms AI内战)",
                    3 => "3帧 (120ms 人机公平)",
                    _ => "4帧 (160ms 人机公平)",
                },
            ),
        ];

        let start_y = PANEL_Y + 62.0;
        for (i, (label, val)) in rows.iter().enumerate() {
            let ry = start_y + i as f32 * 40.0;
            fill_rect(
                pixmap,
                transform,
                (PANEL_X + 24.0, ry, PANEL_W - 48.0, 32.0),
                0x1E293B,
                255,
            );
            font.draw_text(pixmap, transform, PANEL_X + 38.0, ry + 20.5, 11.0, label, 0xE2E8F0, 255);
            let vw = font.text_width(val, 11.0);
            font.draw_text(
                pixmap,
                transform,
                PANEL_X + PANEL_W - 42.0 - vw,
                ry + 20.5,
                11.0,
                val,
                0x38BDF8,
                255,
            );
        }
    }

    fn draw_keybinds_tab(
        &self,
        pixmap: &mut Pixmap,
        font: &MenuFont,
        transform: Transform,
        player_keys: &[[Key; 5]; 3],
    ) {
        let py = PANEL_Y + 60.0;
        for (p, label) in ["键盘 P1", "键盘 P2", "键盘 P3"].iter().enumerate() {
            let rx = PANEL_X + 24.0 + p as f32 * 130.0;
            let active = self.keybind_profile == p;
            fill_rect(
                pixmap,
                transform,
                (rx, py, 118.0, 28.0),
                if active { 0x0284C7 } else { 0x1E293B },
                255,
            );
            let w = font.text_width(label, 11.0);
            font.draw_text(
                pixmap,
                transform,
                rx + (118.0 - w) / 2.0,
                py + 18.5,
                11.0,
                label,
                if active { 0xFFFFFF } else { 0xCBD5E1 },
                255,
            );
        }

        let start_y = PANEL_Y + 108.0;
        let keys = player_keys[self.keybind_profile];
        for (act, act_name) in ACTION_NAMES.iter().enumerate() {
            let ry = start_y + act as f32 * 48.0;
            let listening = self.capturing == Some((self.keybind_profile, act));
            fill_rect(
                pixmap,
                transform,
                (PANEL_X + 24.0, ry, PANEL_W - 48.0, 38.0),
                if listening { 0x075985 } else { 0x1E293B },
                255,
            );
            font.draw_text(pixmap, transform, PANEL_X + 40.0, ry + 24.0, 12.0, act_name, 0xF1F5F9, 255);
            let badge = if listening {
                "请按任意新键..."
            } else {
                key_name(keys[act])
            };
            let bw = font.text_width(badge, 12.0);
            font.draw_text(
                pixmap,
                transform,
                PANEL_X + PANEL_W - 44.0 - bw,
                ry + 24.0,
                12.0,
                badge,
                if listening { 0xFDE047 } else { 0x38BDF8 },
                255,
            );
        }

        let by = PANEL_Y + PANEL_H - 46.0;
        fill_rect(pixmap, transform, (PANEL_X + 24.0, by, 150.0, 30.0), 0x334155, 255);
        font.draw_text(pixmap, transform, PANEL_X + 48.0, by + 19.5, 11.0, "恢复默认键位", 0xF1F5F9, 255);
    }
}

fn hit((x, y, w, h): (f32, f32, f32, f32), px: f32, py: f32) -> bool {
    px >= x && px <= x + w && py >= y && py <= y + h
}

fn fill_rect(
    pixmap: &mut Pixmap,
    transform: Transform,
    (x, y, w, h): (f32, f32, f32, f32),
    rgb: u32,
    alpha: u8,
) {
    let Some(rect) = Rect::from_xywh(x, y, w, h) else {
        return;
    };
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(
        (rgb >> 16) as u8,
        (rgb >> 8) as u8,
        rgb as u8,
        alpha,
    ));
    pixmap.fill_rect(rect, &p, transform, None);
}
