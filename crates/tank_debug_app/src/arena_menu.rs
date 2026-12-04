//! 统一局内菜单栏：集成「席位与团队编排（2~16车自由混编）」、「对战与画面设置」、「键盘玩家任意改键」。

use minifb::Key;
use tank_core::config::{MOVIEHEIGHT, MOVIEWIDTH};
use tank_core::MAX_TANKS;
use tiny_skia::{Color, Paint, Pixmap, PixmapPaint, Rect, Transform};

use crate::input::key_name;
use crate::menus::MenuFont;

/// 单个坦克席位的控制者身份。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeatKind {
    /// 独立真人鼠标玩家（可与键盘玩家同局共存，严格受 10°/tick 限制）。
    HumanMouse,
    /// 真人键盘玩家（支持 3 套可自定义键位：0=键盘1，1=键盘2，2=键盘3）。
    HumanKeyboard(usize),
    /// 内置 Rust Laika AI（训练与实战基准对手）。
    Laika,
    /// 自定义外部战斗程序命令行（通过 `--seat "bot:<cmd>"` 或 `--bot "<cmd>"` 挂载）。
    CustomBot(String),
}

/// 一个完整席位配置（身份 + 可选队伍）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatSpec {
    pub kind: SeatKind,
    /// `None` = 自由混战；`Some(1)` = 红队，`Some(2)` = 蓝队，`Some(3)` = 绿队，`Some(4)` = 黄队。
    pub team: Option<u8>,
}

impl SeatSpec {
    pub fn new(kind: SeatKind, team: Option<u8>) -> Self {
        Self { kind, team }
    }

    /// 解析 CLI 参数，支持可选 `@red` / `@blue` / `@green` / `@yellow` 队伍后缀。
    pub fn parse_cli(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let (kind_part, team) = if let Some(idx) = trimmed.rfind('@') {
            let suffix = trimmed[idx + 1..].trim().to_ascii_lowercase();
            let parsed_team = match suffix.as_str() {
                "red" | "r" | "1" => Some(Some(1)),
                "blue" | "b" | "2" => Some(Some(2)),
                "green" | "g" | "3" => Some(Some(3)),
                "yellow" | "y" | "gold" | "4" => Some(Some(4)),
                "ffa" | "none" | "0" => Some(None),
                _ => None,
            };
            if let Some(t) = parsed_team {
                (&trimmed[..idx], t)
            } else {
                (trimmed, None)
            }
        } else {
            (trimmed, None)
        };
        let kind = SeatKind::parse_cli(kind_part)?;
        Some(Self { kind, team })
    }

    pub fn cycle_team(&mut self) {
        self.team = match self.team {
            None => Some(1),
            Some(1) => Some(2),
            Some(2) => Some(3),
            Some(3) => Some(4),
            _ => None,
        };
    }

    pub fn team_label(&self) -> &'static str {
        match self.team {
            None => "混战",
            Some(1) => "红队",
            Some(2) => "蓝队",
            Some(3) => "绿队",
            Some(4) => "黄队",
            _ => "混战",
        }
    }

    pub fn team_color(&self, slot: usize) -> u32 {
        match self.team {
            Some(1) => 0xE61919,
            Some(2) => 0x1A53FF,
            Some(3) => 0x19D919,
            Some(4) => 0xE6B800,
            _ => SEAT_COLORS[slot % SEAT_COLORS.len()],
        }
    }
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
            Self::Laika => custom_cmds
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
            Self::CustomBot(_) => "外部 Bot",
        }
    }

    pub fn hud_name(&self, slot: usize) -> String {
        match self {
            Self::HumanMouse => "鼠标玩家".to_string(),
            Self::HumanKeyboard(p) => format!("键盘P{}", p + 1),
            Self::Laika => format!("Laika-{}", slot + 1),
            Self::CustomBot(_) => format!("Ext-{}", slot + 1),
        }
    }

    pub fn external_cmd(&self) -> Option<&str> {
        match self {
            Self::CustomBot(cmd) => Some(cmd.as_str()),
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
            show_trails: false,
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
    QuitGame,
    UpdateSettings(ArenaSettingsSnapshot),
    StartKeyCapture { profile: usize, action: usize },
    ResetKeybinds,
}

const SEAT_COLORS: [u32; 16] = [
    0xE61919, 0x19D919, 0x1A53FF, 0x626A78, 0xFF8C00, 0x00C8D7, 0x9B30E8, 0xE6B800, 0xF02492,
    0x17A6A6, 0x82D400, 0xF24E24, 0x4270F0, 0x2EC480, 0xDB1A47, 0x758A9E,
];

const ACTION_NAMES: [&str; 5] = ["前进", "后退", "左转", "右转", "开火"];

const TRIGGER_RECT: (f32, f32, f32, f32) = (10.0, 8.0, 150.0, 26.0);
const PANEL_W: f32 = 588.0;
const PANEL_H: f32 = 460.0;

pub struct UnifiedMenuState {
    pub open: bool,
    pub tab: MenuTab,
    pub seats: Vec<SeatSpec>,
    pub custom_bot_cmds: Vec<String>,
    pub settings: ArenaSettingsSnapshot,
    pub keybind_profile: usize,
    pub capturing: Option<(usize, usize)>,
}

impl UnifiedMenuState {
    pub fn new(
        seats: Vec<SeatSpec>,
        custom_bot_cmds: Vec<String>,
        settings: ArenaSettingsSnapshot,
    ) -> Self {
        let seats = if seats.len() >= 2 {
            seats
        } else {
            vec![
                SeatSpec::new(SeatKind::HumanMouse, None),
                SeatSpec::new(SeatKind::Laika, None),
            ]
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

    fn panel_origin(stage_w: f32, stage_h: f32) -> (f32, f32) {
        (
            ((stage_w - PANEL_W) / 2.0).max(8.0),
            ((stage_h - PANEL_H) / 2.0).max(8.0),
        )
    }

    pub fn click(&mut self, x: f32, y: f32, stage_w: f32, stage_h: f32) -> UnifiedMenuAction {
        if hit(TRIGGER_RECT, x, y) {
            self.toggle();
            return UnifiedMenuAction::Consumed;
        }
        if !self.open {
            return UnifiedMenuAction::None;
        }
        let (px, py) = Self::panel_origin(stage_w, stage_h);
        if !hit((px, py, PANEL_W, PANEL_H), x, y) {
            self.open = false;
            self.capturing = None;
            return UnifiedMenuAction::Consumed;
        }

        let tabs = [
            (MenuTab::Seats, (px + 14.0, py + 12.0, 128.0, 28.0)),
            (MenuTab::Settings, (px + 150.0, py + 12.0, 128.0, 28.0)),
            (MenuTab::Keybinds, (px + 286.0, py + 12.0, 128.0, 28.0)),
        ];
        for (tab, rect) in tabs {
            if hit(rect, x, y) {
                self.tab = tab;
                self.capturing = None;
                return UnifiedMenuAction::Consumed;
            }
        }
        // 退出游戏按钮 & 关闭菜单按钮
        if hit((px + PANEL_W - 154.0, py + 12.0, 72.0, 28.0), x, y) {
            return UnifiedMenuAction::QuitGame;
        }
        if hit((px + PANEL_W - 74.0, py + 12.0, 60.0, 28.0), x, y) {
            self.open = false;
            self.capturing = None;
            return UnifiedMenuAction::Consumed;
        }

        match self.tab {
            MenuTab::Seats => self.click_seats_tab(x, y, px, py),
            MenuTab::Settings => self.click_settings_tab(x, y, px, py),
            MenuTab::Keybinds => self.click_keybinds_tab(x, y, px, py),
        }
    }

    fn click_seats_tab(&mut self, x: f32, y: f32, px: f32, py: f32) -> UnifiedMenuAction {
        type PresetFn = fn() -> Vec<SeatSpec>;
        let presets: [PresetFn; 4] = [
            || {
                vec![
                    SeatSpec::new(SeatKind::HumanMouse, None),
                    SeatSpec::new(SeatKind::Laika, None),
                ]
            },
            || {
                vec![
                    SeatSpec::new(SeatKind::HumanKeyboard(0), None),
                    SeatSpec::new(SeatKind::HumanKeyboard(1), None),
                ]
            },
            || {
                vec![
                    SeatSpec::new(SeatKind::HumanMouse, Some(1)),
                    SeatSpec::new(SeatKind::Laika, Some(1)),
                    SeatSpec::new(SeatKind::Laika, Some(1)),
                    SeatSpec::new(SeatKind::Laika, Some(1)),
                    SeatSpec::new(SeatKind::Laika, Some(2)),
                    SeatSpec::new(SeatKind::Laika, Some(2)),
                    SeatSpec::new(SeatKind::Laika, Some(2)),
                    SeatSpec::new(SeatKind::Laika, Some(2)),
                ]
            },
            || {
                vec![
                    SeatSpec::new(SeatKind::HumanMouse, None),
                    SeatSpec::new(SeatKind::HumanKeyboard(0), None),
                    SeatSpec::new(SeatKind::Laika, None),
                    SeatSpec::new(SeatKind::Laika, None),
                    SeatSpec::new(SeatKind::Laika, None),
                    SeatSpec::new(SeatKind::Laika, None),
                ]
            },
        ];
        let row_y = py + 52.0;
        for (i, builder) in presets.iter().enumerate() {
            let rx = px + 14.0 + i as f32 * 141.0;
            if hit((rx, row_y, 134.0, 24.0), x, y) {
                self.seats = builder();
                return UnifiedMenuAction::Consumed;
            }
        }

        let cy = py + 84.0;
        if hit((px + 14.0, cy, 84.0, 24.0), x, y) && self.seats.len() > 2 {
            self.seats.pop();
            return UnifiedMenuAction::Consumed;
        }
        if hit((px + 204.0, cy, 84.0, 24.0), x, y) && self.seats.len() < MAX_TANKS {
            self.seats.push(SeatSpec::new(SeatKind::Laika, None));
            return UnifiedMenuAction::Consumed;
        }

        let grid_y = py + 116.0;
        for idx in 0..self.seats.len() {
            let col = idx / 8;
            let row = idx % 8;
            let cx = px + 14.0 + col as f32 * 284.0;
            let ry = grid_y + row as f32 * 34.0;
            // 右侧队伍按钮区域：点击切换 混战/红队/蓝队/绿队/黄队
            if hit((cx + 194.0, ry, 82.0, 28.0), x, y) {
                self.seats[idx].cycle_team();
                return UnifiedMenuAction::Consumed;
            }
            // 左侧身份区域：点击切换 真人鼠标/键盘P1..P3/Laika/外部Bot
            if hit((cx, ry, 192.0, 28.0), x, y) {
                self.seats[idx].kind = self.seats[idx].kind.cycle_next(&self.custom_bot_cmds);
                return UnifiedMenuAction::Consumed;
            }
        }

        let by = py + PANEL_H - 42.0;
        if hit((px + 14.0, by, 184.0, 30.0), x, y) {
            self.open = false;
            return UnifiedMenuAction::ApplySeatsAndStart;
        }
        if hit((px + 210.0, by, 130.0, 30.0), x, y) {
            self.open = false;
            return UnifiedMenuAction::RestartRound;
        }
        if hit((px + PANEL_W - 134.0, by, 120.0, 30.0), x, y) {
            self.open = false;
            return UnifiedMenuAction::Consumed;
        }
        UnifiedMenuAction::Consumed
    }

    fn click_settings_tab(&mut self, x: f32, y: f32, px: f32, py: f32) -> UnifiedMenuAction {
        let start_y = py + 62.0;
        for row in 0..8usize {
            let ry = start_y + row as f32 * 42.0;
            if hit((px + 24.0, ry, PANEL_W - 48.0, 34.0), x, y) {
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

    fn click_keybinds_tab(&mut self, x: f32, y: f32, px: f32, py: f32) -> UnifiedMenuAction {
        let row_y = py + 60.0;
        for p in 0..3usize {
            let rx = px + 24.0 + p as f32 * 130.0;
            if hit((rx, row_y, 118.0, 28.0), x, y) {
                self.keybind_profile = p;
                self.capturing = None;
                return UnifiedMenuAction::Consumed;
            }
        }

        let start_y = py + 108.0;
        for act in 0..5usize {
            let ry = start_y + act as f32 * 48.0;
            if hit((px + 24.0, ry, PANEL_W - 48.0, 38.0), x, y) {
                self.capturing = Some((self.keybind_profile, act));
                return UnifiedMenuAction::StartKeyCapture {
                    profile: self.keybind_profile,
                    action: act,
                };
            }
        }

        let by = py + PANEL_H - 46.0;
        if hit((px + 24.0, by, 150.0, 30.0), x, y) {
            self.capturing = None;
            return UnifiedMenuAction::ResetKeybinds;
        }
        UnifiedMenuAction::Consumed
    }
}

#[derive(PartialEq, Eq)]
struct TriggerCacheKey {
    open: bool,
    sx: u32,
    sy: u32,
    tx: u32,
    ty: u32,
    x0: u32,
    y0: u32,
    w: u32,
    h: u32,
}

/// 缓存左上角常驻「菜单 / 设置 (Esc)」按钮的离屏位图，避免 120Hz 每帧重光栅化中文字形。
#[derive(Default)]
pub struct TriggerButtonCache {
    pixmap: Option<Pixmap>,
    key: Option<TriggerCacheKey>,
}

impl UnifiedMenuState {
    #[allow(clippy::too_many_arguments)]
    pub fn draw_cached(
        &self,
        pixmap: &mut Pixmap,
        font: &MenuFont,
        transform: Transform,
        stage_w: f32,
        stage_h: f32,
        player_keys: &[[Key; 5]; 3],
        cache: &mut TriggerButtonCache,
    ) {
        let (rx, ry, rw, rh) = TRIGGER_RECT;
        let x0 = (transform.tx + rx * transform.sx)
            .floor()
            .clamp(0.0, pixmap.width() as f32) as u32;
        let y0 = (transform.ty + ry * transform.sy)
            .floor()
            .clamp(0.0, pixmap.height() as f32) as u32;
        let x1 = (transform.tx + (rx + rw) * transform.sx)
            .ceil()
            .clamp(0.0, pixmap.width() as f32) as u32;
        let y1 = (transform.ty + (ry + rh) * transform.sy)
            .ceil()
            .clamp(0.0, pixmap.height() as f32) as u32;
        if x1 > x0 && y1 > y0 {
            let w = x1 - x0;
            let h = y1 - y0;
            let key = TriggerCacheKey {
                open: self.open,
                sx: transform.sx.to_bits(),
                sy: transform.sy.to_bits(),
                tx: transform.tx.to_bits(),
                ty: transform.ty.to_bits(),
                x0,
                y0,
                w,
                h,
            };
            if cache.key.as_ref() != Some(&key)
                || cache
                    .pixmap
                    .as_ref()
                    .is_none_or(|p| p.width() != w || p.height() != h)
            {
                if let Some(mut btn) = Pixmap::new(w, h) {
                    let local_tf = transform.post_translate(-(x0 as f32), -(y0 as f32));
                    self.draw_trigger_button(&mut btn, font, local_tf);
                    cache.pixmap = Some(btn);
                    cache.key = Some(key);
                }
            }
            if let Some(btn) = cache.pixmap.as_ref() {
                pixmap.draw_pixmap(
                    x0 as i32,
                    y0 as i32,
                    btn.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            } else {
                self.draw_trigger_button(pixmap, font, transform);
            }
        }
        if !self.open {
            return;
        }
        self.draw_open_panel(pixmap, font, transform, stage_w, stage_h, player_keys);
    }

    fn draw_trigger_button(&self, pixmap: &mut Pixmap, font: &MenuFont, transform: Transform) {
        fill_rect(
            pixmap,
            transform,
            TRIGGER_RECT,
            if self.open { 0x0284C7 } else { 0x1E293B },
            240,
        );
        fill_rect(
            pixmap,
            transform,
            (TRIGGER_RECT.0, TRIGGER_RECT.1, 4.0, TRIGGER_RECT.3),
            0x38BDF8,
            255,
        );
        let btn_lbl = if self.open {
            "关闭菜单 (Esc)"
        } else {
            "菜单 / 设置 (Esc)"
        };
        font.draw_text(
            pixmap,
            transform,
            TRIGGER_RECT.0 + 14.0,
            TRIGGER_RECT.1 + 17.0,
            11.0,
            btn_lbl,
            0xF8FAFC,
            255,
        );
    }

    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn draw(
        &self,
        pixmap: &mut Pixmap,
        font: &MenuFont,
        transform: Transform,
        stage_w: f32,
        stage_h: f32,
        player_keys: &[[Key; 5]; 3],
    ) {
        self.draw_trigger_button(pixmap, font, transform);
        if !self.open {
            return;
        }
        self.draw_open_panel(pixmap, font, transform, stage_w, stage_h, player_keys);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_open_panel(
        &self,
        pixmap: &mut Pixmap,
        font: &MenuFont,
        transform: Transform,
        stage_w: f32,
        stage_h: f32,
        player_keys: &[[Key; 5]; 3],
    ) {

        let (px, py) = Self::panel_origin(stage_w, stage_h);
        let full_w = stage_w.max(MOVIEWIDTH as f32);
        let full_h = stage_h.max(MOVIEHEIGHT as f32);

        // 2. 全屏半透明遮罩 + 主面板底板
        fill_rect(pixmap, transform, (0.0, 0.0, full_w, full_h), 0x0B111A, 185);
        fill_rect(
            pixmap,
            transform,
            (px - 1.5, py - 1.5, PANEL_W + 3.0, PANEL_H + 3.0),
            0x334155,
            255,
        );
        fill_rect(pixmap, transform, (px, py, PANEL_W, PANEL_H), 0x141C27, 252);

        // 3. 顶部标签页 + 退出游戏 + 关闭
        let tabs = [
            (MenuTab::Seats, "席位与团队", px + 14.0),
            (MenuTab::Settings, "对战设置", px + 150.0),
            (MenuTab::Keybinds, "键盘改键", px + 286.0),
        ];
        for (tab, label, tx) in tabs {
            let active = self.tab == tab;
            fill_rect(
                pixmap,
                transform,
                (tx, py + 12.0, 128.0, 28.0),
                if active { 0x0284C7 } else { 0x1E293B },
                255,
            );
            let w = font.text_width(label, 11.5);
            font.draw_text(
                pixmap,
                transform,
                tx + (128.0 - w) / 2.0,
                py + 30.5,
                11.5,
                label,
                if active { 0xFFFFFF } else { 0xCBD5E1 },
                255,
            );
        }
        let quit_x = px + PANEL_W - 154.0;
        fill_rect(pixmap, transform, (quit_x, py + 12.0, 72.0, 28.0), 0x991B1B, 255);
        font.draw_text(pixmap, transform, quit_x + 12.0, py + 30.0, 10.5, "退出游戏", 0xFEE2E2, 255);

        let close_x = px + PANEL_W - 74.0;
        fill_rect(pixmap, transform, (close_x, py + 12.0, 60.0, 28.0), 0x334155, 255);
        font.draw_text(pixmap, transform, close_x + 15.0, py + 30.0, 10.5, "关闭", 0xE2E8F0, 255);

        match self.tab {
            MenuTab::Seats => self.draw_seats_tab(pixmap, font, transform, px, py),
            MenuTab::Settings => self.draw_settings_tab(pixmap, font, transform, px, py),
            MenuTab::Keybinds => {
                self.draw_keybinds_tab(pixmap, font, transform, px, py, player_keys)
            }
        }
    }

    fn draw_seats_tab(
        &self,
        pixmap: &mut Pixmap,
        font: &MenuFont,
        transform: Transform,
        px: f32,
        py: f32,
    ) {
        let row_y = py + 52.0;
        for (i, label) in ["预设:1P打AI", "预设:2P本地", "预设:红蓝4v4", "预设:6车混战"]
            .iter()
            .enumerate()
        {
            let rx = px + 14.0 + i as f32 * 141.0;
            fill_rect(pixmap, transform, (rx, row_y, 134.0, 24.0), 0x1E293B, 255);
            let w = font.text_width(label, 9.5);
            font.draw_text(
                pixmap,
                transform,
                rx + (134.0 - w) / 2.0,
                row_y + 16.0,
                9.5,
                label,
                0xCBD5E1,
                255,
            );
        }

        let cy = py + 84.0;
        fill_rect(pixmap, transform, (px + 14.0, cy, 84.0, 24.0), 0x334155, 255);
        font.draw_text(pixmap, transform, px + 32.0, cy + 16.0, 10.0, "- 减少", 0xF1F5F9, 255);

        let count_txt = format!("当前 {} 车", self.seats.len());
        font.draw_text(pixmap, transform, px + 114.0, cy + 16.5, 11.0, &count_txt, 0x38BDF8, 255);

        fill_rect(pixmap, transform, (px + 204.0, cy, 84.0, 24.0), 0x0369A1, 255);
        font.draw_text(pixmap, transform, px + 222.0, cy + 16.0, 10.0, "+ 添加", 0xFFFFFF, 255);

        font.draw_text(
            pixmap,
            transform,
            px + 300.0,
            cy + 16.0,
            9.5,
            "点左侧切换身份 · 点右侧按钮分队",
            0x94A3B8,
            255,
        );

        let grid_y = py + 116.0;
        for (idx, seat) in self.seats.iter().enumerate() {
            let col = idx / 8;
            let row = idx % 8;
            let cx = px + 14.0 + col as f32 * 284.0;
            let ry = grid_y + row as f32 * 34.0;
            let bar_color = seat.team_color(idx);
            fill_rect(pixmap, transform, (cx, ry, 192.0, 28.0), 0x1E293B, 255);
            fill_rect(pixmap, transform, (cx, ry, 5.0, 28.0), bar_color, 255);
            let left_label = format!("#{:02}", idx + 1);
            font.draw_text(pixmap, transform, cx + 11.0, ry + 18.0, 9.5, &left_label, 0x94A3B8, 255);
            font.draw_text(
                pixmap,
                transform,
                cx + 42.0,
                ry + 18.0,
                10.5,
                seat.kind.display_label(),
                0xF8FAFC,
                255,
            );

            // 右侧队伍切换按钮
            let team_bg = match seat.team {
                Some(1) => 0x7F1D1D,
                Some(2) => 0x1E3A8A,
                Some(3) => 0x14532D,
                Some(4) => 0x713F12,
                _ => 0x263244,
            };
            fill_rect(pixmap, transform, (cx + 194.0, ry, 82.0, 28.0), team_bg, 255);
            let tlabel = seat.team_label();
            let tw = font.text_width(tlabel, 10.0);
            font.draw_text(
                pixmap,
                transform,
                cx + 194.0 + (82.0 - tw) / 2.0,
                ry + 18.0,
                10.0,
                tlabel,
                0xF8FAFC,
                255,
            );
        }

        let by = py + PANEL_H - 42.0;
        fill_rect(pixmap, transform, (px + 14.0, by, 184.0, 30.0), 0x16A34A, 255);
        font.draw_text(pixmap, transform, px + 46.0, by + 19.5, 11.5, "应用并开始新局", 0xFFFFFF, 255);

        fill_rect(pixmap, transform, (px + 210.0, by, 130.0, 30.0), 0x334155, 255);
        font.draw_text(pixmap, transform, px + 244.0, by + 19.5, 11.0, "重开本局", 0xF1F5F9, 255);

        fill_rect(pixmap, transform, (px + PANEL_W - 134.0, by, 120.0, 30.0), 0x1E293B, 255);
        font.draw_text(
            pixmap,
            transform,
            px + PANEL_W - 102.0,
            by + 19.5,
            11.0,
            "返回对局",
            0xCBD5E1,
            255,
        );
    }

    fn draw_settings_tab(
        &self,
        pixmap: &mut Pixmap,
        font: &MenuFont,
        transform: Transform,
        px: f32,
        py: f32,
    ) {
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

        let start_y = py + 62.0;
        for (i, (label, val)) in rows.iter().enumerate() {
            let ry = start_y + i as f32 * 42.0;
            fill_rect(
                pixmap,
                transform,
                (px + 24.0, ry, PANEL_W - 48.0, 34.0),
                0x1E293B,
                255,
            );
            font.draw_text(pixmap, transform, px + 38.0, ry + 21.5, 11.0, label, 0xE2E8F0, 255);
            let vw = font.text_width(val, 11.0);
            font.draw_text(
                pixmap,
                transform,
                px + PANEL_W - 42.0 - vw,
                ry + 21.5,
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
        px: f32,
        py: f32,
        player_keys: &[[Key; 5]; 3],
    ) {
        let row_y = py + 60.0;
        for (p, label) in ["键盘 P1", "键盘 P2", "键盘 P3"].iter().enumerate() {
            let rx = px + 24.0 + p as f32 * 130.0;
            let active = self.keybind_profile == p;
            fill_rect(
                pixmap,
                transform,
                (rx, row_y, 118.0, 28.0),
                if active { 0x0284C7 } else { 0x1E293B },
                255,
            );
            let w = font.text_width(label, 11.0);
            font.draw_text(
                pixmap,
                transform,
                rx + (118.0 - w) / 2.0,
                row_y + 18.5,
                11.0,
                label,
                if active { 0xFFFFFF } else { 0xCBD5E1 },
                255,
            );
        }

        let start_y = py + 108.0;
        let keys = player_keys[self.keybind_profile];
        for (act, act_name) in ACTION_NAMES.iter().enumerate() {
            let ry = start_y + act as f32 * 48.0;
            let listening = self.capturing == Some((self.keybind_profile, act));
            fill_rect(
                pixmap,
                transform,
                (px + 24.0, ry, PANEL_W - 48.0, 38.0),
                if listening { 0x075985 } else { 0x1E293B },
                255,
            );
            font.draw_text(pixmap, transform, px + 40.0, ry + 24.0, 12.0, act_name, 0xF1F5F9, 255);
            let badge = if listening {
                "请按任意新键..."
            } else {
                key_name(keys[act])
            };
            let bw = font.text_width(badge, 12.0);
            font.draw_text(
                pixmap,
                transform,
                px + PANEL_W - 44.0 - bw,
                ry + 24.0,
                12.0,
                badge,
                if listening { 0xFDE047 } else { 0x38BDF8 },
                255,
            );
        }

        let by = py + PANEL_H - 46.0;
        fill_rect(pixmap, transform, (px + 24.0, by, 150.0, 30.0), 0x334155, 255);
        font.draw_text(pixmap, transform, px + 48.0, by + 19.5, 11.0, "恢复默认键位", 0xF1F5F9, 255);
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
