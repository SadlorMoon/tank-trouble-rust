//! The game menu: a home screen and five pages in one `800 × 440` panel.
//!
//! Every page is first laid out as a list of widgets; drawing and clicking both read
//! that same list, so a button can never be drawn in one place and hit in another.
//! Words are plain Chinese for players, not developer terms.

use super::*;

pub(super) const PANEL_W: f32 = 800.0;
pub(super) const PANEL_H: f32 = 440.0;

// --- Theme: a white panel, black ink and light-grey cards. Colour appears only where
// it means something: a team's dot, the online status dot, an error line. ---
const VEIL: u32 = 0x0F1115;
const PANEL: u32 = 0xFFFFFF;
const PANEL_EDGE: u32 = 0xE3E5E9;
const CARD: u32 = 0xF3F4F6;
const CARD_HOVER: u32 = 0xE8EAED;
const CARD_EDGE: u32 = 0xDCDFE3;
const TEXT: u32 = 0x1F2329;
const TEXT_SUB: u32 = 0x5B616A;
const TEXT_MUTED: u32 = 0x8B9199;
/// Filled buttons, chosen options and switches that are on.
const INK: u32 = 0x1F2329;
const INK_HOVER: u32 = 0x3A3F47;
/// Things that cannot be pressed right now.
const OFF: u32 = 0xB9BDC4;
const GOOD: u32 = 0x2E9E5B;
const WAIT: u32 = 0xD08A10;
const BAD: u32 = 0xD23B3B;

pub(super) const SETTINGS_SECTIONS: [&str; 6] = ["操作", "画面", "声音", "对局规则", "外观包", "开发者"];
pub(super) const REPLAY_ROWS: usize = 5;
pub(super) const MOD_ROWS: usize = 3;

const TEAM_NAMES: [&str; 8] = ["红队", "蓝队", "绿队", "橙队", "紫队", "青队", "粉队", "碧队"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Icon {
    Play,
    Tanks,
    Team,
    Online,
    Replay,
    Gear,
    Fullscreen,
    /// A phone lying on its side.
    Rotate,
    Restart,
    Person,
    Robot,
    Eye,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Look {
    /// The one amber action of a page.
    Primary,
    Secondary,
    /// Outline only (back, small page actions).
    Ghost,
    /// Big home tile with an icon and a hot-key number.
    Tile(char),
    /// A pick card (who plays); `true` when chosen.
    Pick(bool),
    /// One segment of a choice row; `true` when chosen.
    Seg(bool),
    /// A value that changes on each click.
    Cycle,
    /// A team chip in the team's colour.
    Chip(u32),
    /// A list row (replays, skin and sound packs); `true` when in use.
    ListRow(bool),
    /// A settings section on the left; `true` when open.
    Section(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum RowCtl {
    Switch(bool),
    Cycle(String),
    Action(&'static str),
    Stepper { dec: UiHit, inc: UiHit, value: String, dec_on: bool, inc_on: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum W {
    Label { x: f32, y: f32, w: f32, text: String, size: f32, bold: bool, color: u32, align: TextAlign },
    Boxed { r: UiRect, fill: u32, edge: Option<u32>, radius: f32 },
    /// A coloured stripe or dot.
    Mark { r: UiRect, rgb: u32 },
    Button { r: UiRect, hit: Option<UiHit>, text: String, sub: String, look: Look, icon: Option<Icon> },
    /// A settings row; the whole row is the target unless it holds a stepper.
    Row { r: UiRect, hit: Option<UiHit>, title: &'static str, desc: String, ctl: RowCtl },
    Stepper { r: UiRect, dec: UiHit, inc: UiHit, value: String, dec_on: bool, inc_on: bool },
    Field { r: UiRect, id: u8, value: String, placeholder: &'static str, editable: bool },
}

#[allow(clippy::too_many_arguments)]
fn label(v: &mut Vec<W>, x: f32, y: f32, w: f32, text: impl Into<String>, size: f32, bold: bool, color: u32) {
    v.push(W::Label { x, y, w, text: text.into(), size, bold, color, align: TextAlign::Left });
}

#[allow(clippy::too_many_arguments)]
fn label_c(v: &mut Vec<W>, x: f32, y: f32, w: f32, text: impl Into<String>, size: f32, bold: bool, color: u32) {
    v.push(W::Label { x, y, w, text: text.into(), size, bold, color, align: TextAlign::Center });
}

fn button(v: &mut Vec<W>, r: UiRect, hit: Option<UiHit>, text: impl Into<String>, look: Look) {
    v.push(W::Button { r, hit, text: text.into(), sub: String::new(), look, icon: None });
}

fn button_sub(v: &mut Vec<W>, r: UiRect, hit: Option<UiHit>, text: impl Into<String>, sub: impl Into<String>, look: Look, icon: Option<Icon>) {
    v.push(W::Button { r, hit, text: text.into(), sub: sub.into(), look, icon });
}

fn stepper_rects(r: UiRect) -> (UiRect, UiRect) {
    let s = r.h;
    (UiRect::new(r.x, r.y, s, s), UiRect::new(r.x + r.w - s, r.y, s, s))
}

fn row_stepper_rect(r: UiRect) -> UiRect {
    UiRect::new(r.x + r.w - 168.0, r.y + (r.h - 34.0) * 0.5, 156.0, 34.0)
}

pub(super) const fn mode_plain(mode: tank_core::MatchMode) -> &'static str {
    match mode {
        tank_core::MatchMode::Classic => "经典",
        tank_core::MatchMode::Brawl => "乱斗",
        tank_core::MatchMode::ItemSame => "同款道具",
        tank_core::MatchMode::ItemDifferent => "各拿道具",
    }
}

const fn mode_help(mode: tank_core::MatchMode) -> &'static str {
    match mode {
        tank_core::MatchMode::Classic => "原版规则：道具箱隔一阵随机出现。",
        tank_core::MatchMode::Brawl => "开局 3 秒就刷箱，之后不停补箱，道具满天飞。",
        tank_core::MatchMode::ItemSame => "开局每人拿到同一种道具，局内不刷箱。",
        tank_core::MatchMode::ItemDifferent => "开局每人拿到不同的道具，局内不刷箱。",
    }
}

pub(super) const fn preset_plain(p: DuelPreset) -> (&'static str, &'static str) {
    match p {
        DuelPreset::VsLaika => ("单挑电脑", "你对电脑 Laika\nWASD 或方向键移动，空格开火"),
        DuelPreset::LocalTwo => ("双人同屏", "两个人一台电脑\n2P：方向键移动，M 开火"),
        DuelPreset::LocalThree => ("三人同屏", "三个人一台电脑\n3P：IJKL 移动，O 开火"),
        DuelPreset::LaikaWatch => ("看电脑对打", "两个 Laika 互相打\n你只看，不用操作"),
    }
}

const fn mouse_plain(m: MouseMode) -> &'static str {
    match m {
        MouseMode::Off => "不用鼠标",
        MouseMode::Classic => "原版（瞬间转向）",
        MouseMode::New => "限速转向",
    }
}

const fn pacing_plain(p: FramePacing) -> &'static str {
    match p {
        FramePacing::Auto => "自动",
        FramePacing::Hz120 => "120 帧",
        FramePacing::Hz90 => "90 帧",
        FramePacing::Hz60 => "60 帧",
        FramePacing::Hz25 => "25 帧（原版）",
    }
}

const fn labels_plain(m: LabelMode) -> &'static str {
    match m {
        LabelMode::FloatingTranslucent => "名字 + 武器 + 电脑想法",
        LabelMode::CompactNameOnly => "只显示名字",
        LabelMode::Hidden => "不显示",
    }
}

const fn touch_mode_plain(m: crate::touch::JoystickMode) -> &'static str {
    match m {
        crate::touch::JoystickMode::ClassicMouse => "瞬间转向",
        crate::touch::JoystickMode::Smart => "智能（能倒车）",
        crate::touch::JoystickMode::Heading => "按车头方向",
    }
}

fn crate_speed_plain(mult: f64) -> &'static str {
    if mult > 1.4 {
        "慢"
    } else if mult > 0.75 {
        "标准"
    } else {
        "快"
    }
}

pub(super) fn team_name(team: Option<u8>) -> &'static str {
    team.map_or("各自为战", |t| TEAM_NAMES[usize::from(t) % TEAM_NAMES.len()])
}

pub(super) fn team_rgb(team: Option<u8>, slot: usize) -> u32 {
    team.map_or_else(
        || crate::render::TankColors::player(slot, false).body,
        |t| crate::render::TankColors::for_team(t).body,
    )
}

/// Turns stored replay titles such as `[本机] local 8p team r1` into
/// `8 人团队战 · 第 1 局`; other titles pass through unchanged.
pub(super) fn friendly_replay_title(raw: &str) -> String {
    let body = raw.trim().strip_prefix("[本机]").unwrap_or(raw).trim();
    let words: Vec<&str> = body.split([' ', '_']).filter(|w| !w.is_empty()).collect();
    let Some(&first) = words.first() else { return raw.to_owned() };
    let mut parts: Vec<String> = Vec::new();
    let mut i = match first {
        "local" => 1,
        "srv" => {
            parts.push(words.get(1).map_or_else(|| "联机".to_owned(), |room| format!("联机房间 {room}")));
            2
        }
        _ => return raw.to_owned(),
    };
    let mut unfinished = false;
    while i < words.len() {
        let w = words[i];
        match w {
            "1v1" if words.get(i + 1) == Some(&"laika") => {
                parts.push("单挑 Laika".to_owned());
                i += 1;
            }
            "partial" | "part" | "restart" => unfinished = true,
            _ => {
                if let Some(n) = w.strip_suffix('p').filter(|n| n.parse::<u8>().is_ok()) {
                    match words.get(i + 1) {
                        Some(&"team") => {
                            parts.push(format!("{n} 人团队战"));
                            i += 1;
                        }
                        Some(&"ffa") => {
                            parts.push(format!("{n} 人混战"));
                            i += 1;
                        }
                        _ => parts.push(format!("{n} 人")),
                    }
                } else if let Some(r) = w.strip_prefix('r').filter(|r| r.parse::<u32>().is_ok()) {
                    parts.push(format!("第 {r} 局"));
                } else {
                    parts.push(w.to_owned());
                }
            }
        }
        i += 1;
    }
    let mut title = parts.join(" · ");
    if unfinished {
        title.push_str("（没打完）");
    }
    if title.is_empty() { raw.to_owned() } else { title }
}

impl ClientApp {
    /// All widgets of the open page, in drawing order.
    pub(super) fn menu_widgets(&self) -> Vec<W> {
        let mut v = Vec::with_capacity(72);
        match self.active_tab {
            MenuTab::Home => self.menu_home(&mut v),
            MenuTab::Duel => {
                menu_header(&mut v, "快速对战", self.keys_shown());
                self.menu_duel(&mut v);
            }
            MenuTab::Multi => {
                menu_header(&mut v, "多人编队", self.keys_shown());
                self.menu_multi(&mut v);
            }
            MenuTab::Online => {
                menu_header(&mut v, "联机对战", self.keys_shown());
                self.menu_online(&mut v);
            }
            MenuTab::Replay => {
                menu_header(&mut v, "回放", self.keys_shown());
                self.menu_replays(&mut v);
            }
            MenuTab::Settings => {
                menu_header(&mut v, "设置", self.keys_shown());
                self.menu_settings(&mut v);
            }
        }
        v
    }

    /// A touch screen held upright, or already turned sideways by the game.
    pub(super) fn offer_phone_landscape(&self) -> bool {
        self.coarse_pointer_device
            && (self.native_landscape_active
                || self.touch.force_landscape_active()
                || self.last_viewport.css_width < self.last_viewport.css_height)
    }

    /// Keyboard hints only help with a keyboard: a phone or tablet hides them.
    fn keys_shown(&self) -> bool {
        !self.coarse_pointer_device
    }

    fn key_hint(&self, hint: &'static str) -> &'static str {
        if self.keys_shown() {
            hint
        } else {
            ""
        }
    }

    fn menu_home(&self, v: &mut Vec<W>) {
        label(v, 36.0, 66.0, 340.0, "坦克动荡", 46.0, true, TEXT);
        label(v, 36.0, 111.0, 340.0, "4399 经典复刻 · 1～8 人 · 本机或联机", 14.5, false, TEXT_SUB);

        let (who, _) = preset_plain(self.pending_preset);
        let maze = if self.pending_large_maze { "大迷宫" } else { "标准迷宫" };
        button_sub(
            v,
            UiRect::new(36.0, 146.0, 340.0, 78.0),
            Some(UiHit::DuelStartMatch),
            "开始对局",
            format!("{who} · {} · {maze}{}", mode_plain(self.pending_mode), self.key_hint("　Enter")),
            Look::Primary,
            Some(Icon::Play),
        );
        button_sub(v, UiRect::new(36.0, 236.0, 164.0, 50.0), Some(UiHit::DuelResumeMatch), "继续", self.key_hint("Esc"), Look::Secondary, Some(Icon::Play));
        button_sub(v, UiRect::new(212.0, 236.0, 164.0, 50.0), Some(UiHit::HomeRestart), "重开本局", self.key_hint("R"), Look::Secondary, Some(Icon::Restart));

        let hint = if self.coarse_pointer_device {
            "左边摇杆移动 · 右边按钮开火 · 点 ☰ 打开菜单"
        } else {
            "移动 WASD / 方向键 · 开火 空格 · 菜单 Esc"
        };
        label(v, 36.0, 404.0, 340.0, hint, 14.0, false, TEXT_MUTED);

        let tiles: [(MenuTab, Icon, &str, &str); 5] = [
            (MenuTab::Duel, Icon::Tanks, "快速对战", "单挑电脑，或几个人同屏"),
            (MenuTab::Multi, Icon::Team, "多人编队", "2～8 人，自由分队"),
            (MenuTab::Online, Icon::Online, "联机对战", "和朋友进同一个房间"),
            (MenuTab::Replay, Icon::Replay, "回放", "看刚打完的对局"),
            (MenuTab::Settings, Icon::Gear, "设置", "操作 · 画面 · 声音"),
        ];
        let tile = |i: usize| {
            let col = (i % 2) as f32;
            let row = (i / 2) as f32;
            UiRect::new(404.0 + col * 190.0, 36.0 + row * 130.0, 178.0, 118.0)
        };
        for (i, (tab, icon, title, sub)) in tiles.into_iter().enumerate() {
            let key = if self.keys_shown() { char::from(b'1' + i as u8) } else { ' ' };
            button_sub(v, tile(i), Some(UiHit::ModalTab(tab)), title, sub, Look::Tile(key), Some(icon));
        }
        if self.offer_phone_landscape() {
            // Phones often keep the page upright and many refuse full screen, so the
            // home screen offers the turn-sideways button instead (full screen stays
            // in 设置 → 画面).
            let (title, sub) = if self.native_landscape_active || self.touch.force_landscape_active() {
                ("恢复竖屏", "转回原来的方向")
            } else {
                ("横屏", "手机没自动转过来时点这里")
            };
            button_sub(v, tile(5), Some(UiHit::SettingsLandscape), title, sub, Look::Tile(' '), Some(Icon::Rotate));
        } else {
            let full = if self.fullscreen_active { "退出全屏" } else { "全屏" };
            button_sub(v, tile(5), Some(UiHit::SettingsFullscreen), full, self.key_hint("F11"), Look::Tile(' '), Some(Icon::Fullscreen));
        }
    }

    fn mode_and_maze_rows(&self, v: &mut Vec<W>, y: f32, maze_locked: bool) {
        label(v, 20.0, y + 20.0, 60.0, "模式", 15.0, true, TEXT_SUB);
        for (i, mode) in [
            tank_core::MatchMode::Classic,
            tank_core::MatchMode::Brawl,
            tank_core::MatchMode::ItemSame,
            tank_core::MatchMode::ItemDifferent,
        ]
        .into_iter()
        .enumerate()
        {
            let r = UiRect::new(72.0 + i as f32 * 98.0, y, 92.0, 40.0);
            button(v, r, Some(UiHit::SetMode(mode)), mode_plain(mode), Look::Seg(self.pending_mode == mode));
        }
        label(v, 486.0, y + 20.0, 60.0, "迷宫", 15.0, true, TEXT_SUB);
        if maze_locked {
            button(v, UiRect::new(538.0, y, 242.0, 40.0), Some(UiHit::SetLargeMaze(true)), "大迷宫（5 人起固定）", Look::Seg(true));
        } else {
            for (i, (large, text)) in [(false, "标准"), (true, "大迷宫")].into_iter().enumerate() {
                let r = UiRect::new(538.0 + i as f32 * 124.0, y, 118.0, 40.0);
                button(v, r, Some(UiHit::SetLargeMaze(large)), text, Look::Seg(self.pending_large_maze == large));
            }
        }
    }

    fn menu_duel(&self, v: &mut Vec<W>) {
        label(v, 20.0, 82.0, 200.0, "谁来玩", 15.0, true, TEXT_SUB);
        for (i, preset) in DuelPreset::ALL.into_iter().enumerate() {
            let (title, sub) = preset_plain(preset);
            let icon = match preset {
                DuelPreset::VsLaika => Icon::Robot,
                DuelPreset::LocalTwo | DuelPreset::LocalThree => Icon::Person,
                DuelPreset::LaikaWatch => Icon::Eye,
            };
            let r = UiRect::new(20.0 + i as f32 * 193.0, 96.0, 181.0, 136.0);
            button_sub(v, r, Some(UiHit::DuelPresetCard(preset)), title, sub, Look::Pick(self.pending_preset == preset), Some(icon));
        }
        label(v, 20.0, 254.0, 200.0, "规则", 15.0, true, TEXT_SUB);
        self.mode_and_maze_rows(v, 266.0, false);

        let vs_ai = self.pending_preset == DuelPreset::VsLaika;
        label(v, 20.0, 338.0, 60.0, "对手", 15.0, true, TEXT_SUB);
        let foe = if vs_ai { format!("电脑：{}", self.bot_display_name(self.duel_ai_kind)) } else { "（单挑电脑时可选）".to_owned() };
        button(v, UiRect::new(72.0, 318.0, 386.0, 40.0), vs_ai.then_some(UiHit::DuelCycleAiKind), foe, Look::Cycle);
        label(v, 486.0, 338.0, 80.0, "鼠标", 15.0, true, TEXT_SUB);
        button(v, UiRect::new(538.0, 318.0, 242.0, 40.0), Some(UiHit::DuelCycleMouse), mouse_plain(self.session.mouse().mode()), Look::Cycle);

        label(v, 20.0, 402.0, 480.0, mode_help(self.pending_mode), 14.0, false, TEXT_MUTED);
        button(v, UiRect::new(520.0, 380.0, 260.0, 46.0), Some(UiHit::DuelStartMatch), format!("开始对局{}", self.key_hint("　Enter")), Look::Primary);
    }

    fn menu_multi(&self, v: &mut Vec<W>) {
        label(v, 20.0, 89.0, 50.0, "人数", 15.0, true, TEXT_SUB);
        v.push(W::Stepper {
            r: UiRect::new(64.0, 72.0, 130.0, 34.0),
            dec: UiHit::BuilderCountDec,
            inc: UiHit::BuilderCountInc,
            value: format!("{} 人", self.builder_count),
            dec_on: self.builder_count > 2,
            inc_on: self.builder_count < 8,
        });
        label(v, 218.0, 89.0, 70.0, "快速分队", 15.0, true, TEXT_SUB);
        for (i, (tpl, text)) in [
            (BuilderTemplate::RedBlue2v2, "2 对 2"),
            (BuilderTemplate::RedBlue3v3, "3 对 3"),
            (BuilderTemplate::RedBlue4v4, "4 对 4"),
            (BuilderTemplate::Challenge1v3, "1 挑 3"),
            (BuilderTemplate::AllFfa, "全员混战"),
        ]
        .into_iter()
        .enumerate()
        {
            button(v, UiRect::new(296.0 + i as f32 * 97.0, 72.0, 91.0, 34.0), Some(UiHit::BuilderApplyTemplate(tpl)), text, Look::Secondary);
        }
        for slot in 0..8 {
            let r = UiRect::new(20.0 + (slot % 2) as f32 * 386.0, 118.0 + (slot / 2) as f32 * 56.0, 374.0, 50.0);
            if slot >= self.builder_count {
                button(v, r, Some(UiHit::BuilderActivateSeat(slot)), format!("＋ 加一位（第 {} 位）", slot + 1), Look::Ghost);
                continue;
            }
            let seat = self.builder_seats[slot];
            let rgb = team_rgb(seat.team, slot);
            v.push(W::Boxed { r, fill: CARD, edge: Some(CARD_EDGE), radius: 10.0 });
            label_c(v, r.x + 26.0, r.y + 25.0, 30.0, format!("{}", slot + 1), 17.0, true, TEXT_SUB);
            let who = match seat.control {
                BuilderControl::Human(0) => "玩家 1 · WASD".to_owned(),
                BuilderControl::Human(1) => "玩家 2 · 方向键".to_owned(),
                BuilderControl::Human(_) => "玩家 3 · IJKL".to_owned(),
                BuilderControl::Bot(k) => format!("电脑 · {}", self.bot_display_name(k)),
            };
            button(v, UiRect::new(r.x + 46.0, r.y + 7.0, 200.0, 36.0), Some(UiHit::BuilderSeatControl(slot)), who, Look::Cycle);
            button(v, UiRect::new(r.x + 254.0, r.y + 7.0, 112.0, 36.0), Some(UiHit::BuilderSeatTeam(slot)), team_name(seat.team), Look::Chip(rgb));
        }
        self.mode_and_maze_rows(v, 342.0, self.builder_count >= 5);
        label(v, 20.0, 410.0, 480.0, "点名字换人，点队伍换颜色；同色的是队友。", 14.0, false, TEXT_MUTED);
        button(v, UiRect::new(520.0, 390.0, 260.0, 44.0), Some(UiHit::BuilderStartMatch), format!("开始对局{}", self.key_hint("　Enter")), Look::Primary);
    }

    fn menu_online(&self, v: &mut Vec<W>) {
        let state = self.net_client.state();
        let connected = state != NetConnState::Disconnected;
        let is_host = self.net_client.is_host();
        let host_lobby = state == NetConnState::InLobby && is_host;
        let (dot, status) = match state {
            NetConnState::Disconnected => (OFF, "还没连接。填好下面几项，点「连接」。".to_owned()),
            NetConnState::Connecting => (WAIT, "正在连接…".to_owned()),
            NetConnState::InLobby => (
                GOOD,
                format!("已进入房间 {}{}", self.net_client.room_id(), if is_host { "（你是房主）" } else { "" }),
            ),
            NetConnState::InMatch => (GOOD, format!("房间 {} 正在对战", self.net_client.room_id())),
        };
        v.push(W::Mark { r: UiRect::new(20.0, 74.0, 10.0, 10.0), rgb: dot });
        label(v, 38.0, 79.0, 560.0, status, 15.0, true, TEXT);
        if let Some(rtt) = self.net_client.rtt_ms() {
            v.push(W::Label { x: 780.0, y: 79.0, w: 160.0, text: format!("延迟 {rtt} 毫秒"), size: 14.0, bold: false, color: TEXT_SUB, align: TextAlign::Right });
        }

        for (x, text) in [(20.0, "服务器地址"), (330.0, "房间号"), (478.0, "你的名字"), (636.0, "身份")] {
            label(v, x, 104.0, 140.0, text, 14.0, false, TEXT_SUB);
        }
        v.push(W::Field { r: UiRect::new(20.0, 114.0, 300.0, 36.0), id: FIELD_ID_WS_URL, value: self.online_ws_url.clone(), placeholder: "ws://服务器:端口/ws", editable: !connected });
        v.push(W::Field { r: UiRect::new(330.0, 114.0, 138.0, 36.0), id: FIELD_ID_ROOM_ID, value: self.online_room_id.clone(), placeholder: "房间号", editable: !connected });
        v.push(W::Field { r: UiRect::new(478.0, 114.0, 148.0, 36.0), id: FIELD_ID_NICKNAME, value: self.online_player_name.clone(), placeholder: "名字", editable: !connected });
        let role = if self.online_role == SeatRole::Human { "上场玩" } else { "只观战" };
        button(v, UiRect::new(636.0, 114.0, 144.0, 36.0), (!connected).then_some(UiHit::LobbyToggleRole), role, Look::Cycle);

        let (conn_text, conn_look) = if connected { ("断开", Look::Secondary) } else { ("连接", Look::Primary) };
        button(v, UiRect::new(20.0, 162.0, 110.0, 36.0), Some(UiHit::LobbyConnectOrDisconnect), conn_text, conn_look);
        button(v, UiRect::new(138.0, 162.0, 138.0, 36.0), (state == NetConnState::InLobby).then_some(UiHit::LobbyCopyInvite), "复制邀请链接", Look::Secondary);
        if host_lobby {
            let cfg = self.net_client.room_config();
            label(v, 290.0, 180.0, 40.0, "人数", 14.0, true, TEXT_SUB);
            v.push(W::Stepper {
                r: UiRect::new(326.0, 162.0, 112.0, 36.0),
                dec: UiHit::LobbyHostCapDec,
                inc: UiHit::LobbyHostCapInc,
                value: format!("{}", cfg.max_tanks),
                dec_on: cfg.max_tanks > 2,
                inc_on: cfg.max_tanks < 8,
            });
            button(v, UiRect::new(446.0, 162.0, 178.0, 36.0), Some(UiHit::LobbyCycleAddBotKind), format!("电脑：{}", self.bot_display_name(self.lobby_add_bot_kind)), Look::Cycle);
            button(v, UiRect::new(630.0, 162.0, 72.0, 36.0), Some(UiHit::LobbyHostAddBot), "＋电脑", Look::Secondary);
            button(v, UiRect::new(708.0, 162.0, 72.0, 36.0), Some(UiHit::LobbyHostRemoveBot), "－电脑", Look::Secondary);
        } else if state == NetConnState::InLobby {
            label(v, 290.0, 180.0, 490.0, "房主决定人数、电脑和规则。", 14.0, false, TEXT_MUTED);
        }

        if !connected {
            label(v, 20.0, 230.0, 760.0, "怎么和朋友一起玩", 16.0, true, TEXT);
            for (i, step) in [
                "1. 一个人先点「连接」，进房间后就是房主。",
                "2. 点「复制邀请链接」发给朋友，朋友打开链接就进同一个房间。",
                "3. 大家都点「我准备好了」，房主点「开始对局」。",
            ]
            .into_iter()
            .enumerate()
            {
                label(v, 20.0, 264.0 + i as f32 * 30.0, 760.0, step, 15.0, false, TEXT_SUB);
            }
            label(v, 20.0, 380.0, 760.0, "选「只观战」就只看不上场。", 14.0, false, TEXT_MUTED);
            return;
        }

        let your = self.net_client.your_slot();
        let seats = self.net_client.seats();
        for slot in 0..8 {
            let r = UiRect::new(20.0 + (slot % 2) as f32 * 386.0, 208.0 + (slot / 2) as f32 * 38.0, 374.0, 33.0);
            let Some(seat) = seats.get(slot).filter(|s| s.occupied) else {
                v.push(W::Boxed { r, fill: PANEL, edge: Some(CARD_EDGE), radius: 8.0 });
                label(v, r.x + 14.0, r.y + 17.0, 300.0, "空位", 14.0, false, TEXT_MUTED);
                continue;
            };
            let rgb = team_rgb(seat.team, slot);
            v.push(W::Boxed { r, fill: CARD, edge: Some(CARD_EDGE), radius: 8.0 });
            let who = match seat.role {
                SeatRole::Human if your == Some(seat.slot) => "你",
                SeatRole::Human => "玩家",
                SeatRole::ServerLaika => "电脑",
                SeatRole::BotBridge => "外部 Bot",
                SeatRole::Spectator => "观战",
            };
            let ready = if seat.ready { "已准备" } else { "没准备" };
            label(v, r.x + 14.0, r.y + 17.0, 236.0, format!("{} · {} · {}", seat.name, who, ready), 14.0, your == Some(seat.slot), TEXT);
            let chip = UiRect::new(r.x + r.w - 94.0, r.y + 3.0, 88.0, 27.0);
            button(v, chip, host_lobby.then_some(UiHit::LobbySeatTeam(slot)), team_name(seat.team), Look::Chip(rgb));
        }

        let cfg = self.net_client.room_config();
        let mode = if cfg.brawl_mode { "乱斗" } else { mode_plain(cfg.mode) };
        button(v, UiRect::new(20.0, 360.0, 170.0, 32.0), host_lobby.then_some(UiHit::LobbyHostToggleBrawl), format!("模式：{mode}"), Look::Cycle);
        let maze = if cfg.large_maze || cfg.max_tanks >= 5 { "迷宫：大" } else { "迷宫：标准" };
        button(v, UiRect::new(198.0, 360.0, 150.0, 32.0), host_lobby.then_some(UiHit::LobbyHostToggleLargeMaze), maze, Look::Cycle);
        if let Some(err) = self.net_client.last_error() {
            label(v, 360.0, 376.0, 420.0, err.to_owned(), 14.0, true, BAD);
        }

        let me_ready = your.and_then(|s| seats.get(usize::from(s))).is_some_and(|s| s.ready);
        let ready_text = if me_ready { "取消准备" } else { "我准备好了" };
        button(v, UiRect::new(20.0, 400.0, 180.0, 36.0), (state == NetConnState::InLobby).then_some(UiHit::LobbyToggleReady), ready_text, Look::Secondary);
        button(v, UiRect::new(560.0, 398.0, 220.0, 40.0), host_lobby.then_some(UiHit::LobbyHostStartMatch), "开始对局", Look::Primary);
    }

    fn menu_replays(&self, v: &mut Vec<W>) {
        button(v, UiRect::new(20.0, 72.0, 150.0, 36.0), Some(UiHit::ReplayImportLocal), "打开回放文件", Look::Secondary);
        button(v, UiRect::new(178.0, 72.0, 166.0, 36.0), Some(UiHit::ReplayExportLatest), "把这局存成文件", Look::Secondary);
        button(v, UiRect::new(352.0, 72.0, 110.0, 36.0), Some(UiHit::ReplayRefreshCatalogs), "刷新列表", Look::Secondary);

        let total = self.total_workshop_replays();
        let start = self.replay_page * REPLAY_ROWS;
        if total == 0 {
            v.push(W::Boxed { r: UiRect::new(20.0, 120.0, 760.0, 236.0), fill: CARD, edge: Some(CARD_EDGE), radius: 12.0 });
            label_c(v, 400.0, 226.0, 600.0, "还没有回放", 20.0, true, TEXT);
            label_c(v, 400.0, 258.0, 600.0, "打完一局会自动存在这里。", 15.0, false, TEXT_SUB);
        }
        for row in 0..REPLAY_ROWS {
            let idx = start + row;
            if idx >= total {
                break;
            }
            let (title, sub) = self.replay_row_text(idx);
            let r = UiRect::new(20.0, 120.0 + row as f32 * 48.0, 760.0, 42.0);
            button_sub(v, r, Some(UiHit::ReplayPlayRow(row)), title, sub, Look::ListRow(false), Some(Icon::Replay));
        }
        let pages = total.div_ceil(REPLAY_ROWS).max(1);
        button(v, UiRect::new(20.0, 366.0, 110.0, 34.0), (self.replay_page > 0).then_some(UiHit::ReplayPagePrev), "‹ 上一页", Look::Ghost);
        label_c(v, 400.0, 383.0, 300.0, format!("第 {}/{} 页 · 共 {} 条", self.replay_page + 1, pages, total), 14.0, false, TEXT_SUB);
        button(v, UiRect::new(670.0, 366.0, 110.0, 34.0), (start + REPLAY_ROWS < total).then_some(UiHit::ReplayPageNext), "下一页 ›", Look::Ghost);
        let hint = if self.keys_shown() {
            "看回放时：空格 暂停 · ←→ 快退快进 · ↑↓ 跳到击杀 · G 接管操作 · Esc 菜单"
        } else {
            "看回放时：点屏幕叫出下面的控制条，可以暂停、拖进度、自己接着打"
        };
        label(v, 20.0, 420.0, 760.0, hint, 14.0, false, TEXT_MUTED);
    }

    fn replay_row_text(&self, idx: usize) -> (String, String) {
        let mem_len = self.memory_len();
        if idx < mem_len {
            let (t, s) = self.memory_metadata(idx).unwrap_or(("回放", ""));
            return (friendly_replay_title(t), s.to_owned());
        }
        self.server_replays.get(idx - mem_len).map_or_else(
            || ("回放".to_owned(), String::new()),
            |r| {
                let local = r.title.starts_with("[本机]");
                let sub = if r.subtitle == "自动录制" || r.subtitle.is_empty() {
                    if local { "本机 · 自动保存".to_owned() } else { "自动保存".to_owned() }
                } else {
                    r.subtitle.clone()
                };
                (friendly_replay_title(&r.title), sub)
            },
        )
    }

    fn menu_settings(&self, v: &mut Vec<W>) {
        let section = usize::from(self.settings_section).min(SETTINGS_SECTIONS.len() - 1);
        for (i, name) in SETTINGS_SECTIONS.into_iter().enumerate() {
            let r = UiRect::new(20.0, 74.0 + i as f32 * 48.0, 150.0, 42.0);
            button(v, r, Some(UiHit::SettingsSection(i as u8)), name, Look::Section(i == section));
        }
        label(v, 20.0, 412.0, 150.0, "改动会自动保存", 13.5, false, TEXT_MUTED);
        let row = |i: usize| UiRect::new(186.0, 74.0 + i as f32 * 54.0, 594.0, 48.0);
        let mut rows: Vec<(Option<UiHit>, &'static str, String, RowCtl)> = Vec::new();
        match section {
            0 => {
                rows.push((Some(UiHit::SettingsCycleMouse), "鼠标瞄准", self.key_hint("按 Z 也能切换").into(), RowCtl::Cycle(mouse_plain(self.session.mouse().mode()).into())));
                rows.push((Some(UiHit::SettingsCycleTouchMode), "手机摇杆", "摇杆推向哪里，坦克怎么转".into(), RowCtl::Cycle(touch_mode_plain(self.touch.config().mode).into())));
                rows.push((Some(UiHit::SettingsToggleFloatingStick), "摇杆跟着手指", "按在左半屏哪里，摇杆就出现在哪里".into(), RowCtl::Switch(self.touch.config().floating_joystick)));
                rows.push((Some(UiHit::SettingsToggleTouchPinned), "一直显示手机按钮", "关掉时，用键盘或鼠标会自动藏起来".into(), RowCtl::Switch(self.touch.pinned_visible())));
                rows.push((Some(UiHit::SettingsOpenTouchEditor), "摆放手机按钮", "拖动摇杆和开火键到顺手的位置".into(), RowCtl::Action("打开")));
                if self.coarse_pointer_device {
                    rows.push((Some(UiHit::SettingsLandscape), "横屏", "手机没自动转过来时，把画面转成横的".into(), RowCtl::Action(if self.native_landscape_active { "关闭" } else { "打开" })));
                }
            }
            1 => {
                rows.push((Some(UiHit::SettingsToggleBulletTrails), "子弹轨迹", "子弹后面拖一条渐渐变淡的线，颜色和坦克一样".into(), RowCtl::Switch(self.session.bullet_trails())));
                rows.push((Some(UiHit::SettingsCycleLabelMode), "头顶名牌", self.key_hint("按 L 也能切换").into(), RowCtl::Cycle(labels_plain(self.session.label_mode()).into())));
                rows.push((Some(UiHit::SettingsCyclePacing), "画面帧数", "屏幕刷新快的可以选更高，更顺滑".into(), RowCtl::Cycle(pacing_plain(self.session.pacing()).into())));
                rows.push((Some(UiHit::SettingsFullscreen), "全屏", if self.keys_shown() { "F11 也行".into() } else { "苹果手机和微信里的浏览器不让网页全屏".into() }, RowCtl::Action(if self.fullscreen_active { "退出全屏" } else { "进入全屏" })));
            }
            2 => {
                rows.push((Some(UiHit::SettingsToggleMute), "音效", self.key_hint("按 U 也能开关").into(), RowCtl::Switch(!self.session.audio_muted())));
                rows.push((None, "音量", String::new(), RowCtl::Stepper {
                    dec: UiHit::SettingsVolumeDec,
                    inc: UiHit::SettingsVolumeInc,
                    value: format!("{}%", (self.audio_volume * 100.0).round() as i32),
                    dec_on: self.audio_volume > 0.001,
                    inc_on: self.audio_volume < 0.999,
                }));
            }
            3 => {
                rows.push((None, "每人同时最多几发子弹", "原版是 5 发".into(), RowCtl::Stepper {
                    dec: UiHit::SettingsBulletsDec,
                    inc: UiHit::SettingsBulletsInc,
                    value: format!("{} 发", self.session.max_bullets()),
                    dec_on: self.session.max_bullets() > 1,
                    inc_on: self.session.max_bullets() < 10,
                }));
                rows.push((None, "场上最多几个道具箱", "0 就是不刷道具".into(), RowCtl::Stepper {
                    dec: UiHit::SettingsCrateMaxDec,
                    inc: UiHit::SettingsCrateMaxInc,
                    value: format!("{} 个", self.session.crate_max()),
                    dec_on: self.session.crate_max() > 0,
                    inc_on: self.session.crate_max() < 6,
                }));
                rows.push((Some(UiHit::SettingsCycleCrateSpeed), "道具箱出现速度", "经典模式里多久刷一个".into(), RowCtl::Cycle(crate_speed_plain(self.session.crate_interval_mult()).into())));
                rows.push((Some(UiHit::SettingsToggleSmoothCollision), "贴墙滑动", "原版手感：擦着墙能滑过去".into(), RowCtl::Switch(self.session.use_smooth_collision())));
                label(v, 186.0, 412.0, 594.0, "规则改动从下一局开始生效。", 13.5, false, TEXT_MUTED);
            }
            4 => {
                self.pack_list(v, 74.0, "坦克皮肤", &self.skin_packs, self.skin_page, &self.selected_skin_id, UiHit::SkinPageCycle, UiHit::SkinSelectRow);
                self.pack_list(v, 250.0, "音效包", &self.sound_packs, self.sound_page, &self.selected_sound_id, UiHit::SoundPageCycle, UiHit::SoundSelectRow);
            }
            _ => {
                rows.push((Some(UiHit::SettingsToggleProbes), "碰撞点", format!("画出坦克的碰撞检测点，查问题用{}", self.key_hint("（P）")), RowCtl::Switch(self.session.show_probes())));
                rows.push((Some(UiHit::SettingsToggleSkin), "原版贴图", format!("关掉后用简单图形画坦克{}", self.key_hint("（V）")), RowCtl::Switch(self.session.use_skin())));
                rows.push((Some(UiHit::DevSpawnCrate), "刷一个道具箱", format!("测试用{}", self.key_hint("（C）")), RowCtl::Action("刷箱")));
                if self.keys_shown() {
                    label(v, 186.0, 260.0, 594.0, "其他快捷键：R 重开 · F4 帧数显示 · G 回放里接管操作", 14.0, false, TEXT_MUTED);
                }
            }
        }
        for (i, (hit, title, desc, ctl)) in rows.into_iter().enumerate() {
            v.push(W::Row { r: row(i), hit, title, desc, ctl });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pack_list(
        &self,
        v: &mut Vec<W>,
        y: f32,
        title: &str,
        packs: &[ModPackItem],
        page: usize,
        selected: &str,
        page_hit: UiHit,
        row_hit: fn(usize) -> UiHit,
    ) {
        label(v, 186.0, y + 10.0, 300.0, title, 15.0, true, TEXT_SUB);
        if packs.len() > MOD_ROWS {
            let pages = packs.len().div_ceil(MOD_ROWS);
            button(v, UiRect::new(660.0, y - 4.0, 120.0, 28.0), Some(page_hit), format!("换一页 {}/{}", page + 1, pages), Look::Ghost);
        }
        let start = page * MOD_ROWS;
        for row in 0..MOD_ROWS {
            let Some(pack) = packs.get(start + row) else { break };
            let r = UiRect::new(186.0, y + 26.0 + row as f32 * 46.0, 594.0, 40.0);
            let sub = if pack.builtin { "游戏自带".to_owned() } else if pack.author.is_empty() { "玩家做的".to_owned() } else { format!("作者：{}", pack.author) };
            button_sub(v, r, Some(row_hit(row)), pack.name.clone(), sub, Look::ListRow(pack.id == selected), None);
        }
    }

    /// The panel-local box of an online text field, for the browser's input overlay.
    pub(super) fn menu_field_rect(&self, field_id: u8) -> Option<UiRect> {
        self.menu_widgets().into_iter().find_map(|w| match w {
            W::Field { r, id, .. } if id == field_id => Some(r),
            _ => None,
        })
    }

    /// What a press at panel-local `(lx, ly)` hits.
    pub(super) fn menu_hit(&self, lx: f32, ly: f32) -> Option<UiHit> {
        let widgets = self.menu_widgets();
        for w in widgets.iter().rev() {
            match *w {
                W::Button { r, hit, .. } if r.contains(lx, ly) => return hit,
                W::Row { r, hit, ref ctl, .. } if r.contains(lx, ly) => {
                    if let RowCtl::Stepper { dec, inc, dec_on, inc_on, .. } = *ctl {
                        let (d, i) = stepper_rects(row_stepper_rect(r));
                        if d.contains(lx, ly) {
                            return dec_on.then_some(dec);
                        }
                        if i.contains(lx, ly) {
                            return inc_on.then_some(inc);
                        }
                        return None;
                    }
                    return hit;
                }
                W::Stepper { r, dec, inc, dec_on, inc_on, .. } if r.contains(lx, ly) => {
                    let (d, i) = stepper_rects(r);
                    if d.contains(lx, ly) {
                        return dec_on.then_some(dec);
                    }
                    if i.contains(lx, ly) {
                        return inc_on.then_some(inc);
                    }
                    return None;
                }
                W::Field { r, id, editable, .. } if r.contains(lx, ly) => {
                    return editable.then_some(UiHit::LobbyFocusField(id));
                }
                _ => {}
            }
        }
        None
    }

    /// Test helper: the panel-local box that answers `want`, if the page shows one.
    #[cfg(test)]
    pub(super) fn menu_rect_of(&self, want: UiHit) -> Option<UiRect> {
        let pick = |r: UiRect, dec: UiHit, inc: UiHit| {
            let (d, i) = stepper_rects(r);
            if dec == want {
                Some(d)
            } else if inc == want {
                Some(i)
            } else {
                None
            }
        };
        self.menu_widgets().into_iter().rev().find_map(|w| match w {
            W::Button { r, hit, .. } if hit == Some(want) => Some(r),
            W::Row { r, ctl: RowCtl::Stepper { dec, inc, .. }, .. } => pick(row_stepper_rect(r), dec, inc),
            W::Row { r, hit, .. } if hit == Some(want) => Some(r),
            W::Stepper { r, dec, inc, .. } => pick(r, dec, inc),
            W::Field { r, id, .. } if UiHit::LobbyFocusField(id) == want => Some(r),
            _ => None,
        })
    }

    /// Test helper: every enabled target on the current page.
    #[cfg(test)]
    pub(super) fn menu_targets(&self) -> Vec<(UiHit, UiRect)> {
        let mut out = Vec::new();
        for w in self.menu_widgets() {
            match w {
                W::Button { r, hit: Some(h), .. } => out.push((h, r)),
                W::Row { r, ctl: RowCtl::Stepper { dec, inc, dec_on, inc_on, .. }, .. } => {
                    let (d, i) = stepper_rects(row_stepper_rect(r));
                    out.extend(dec_on.then_some((dec, d)).into_iter().chain(inc_on.then_some((inc, i))));
                }
                W::Row { r, hit: Some(h), .. } => out.push((h, r)),
                W::Stepper { r, dec, inc, dec_on, inc_on, .. } => {
                    let (d, i) = stepper_rects(r);
                    out.extend(dec_on.then_some((dec, d)).into_iter().chain(inc_on.then_some((inc, i))));
                }
                W::Field { r, id, editable: true, .. } => out.push((UiHit::LobbyFocusField(id), r)),
                _ => {}
            }
        }
        out
    }

    /// Draws the open menu: a veil over the whole battle, then the panel.
    pub(super) fn draw_menu(&self, painter: &mut dyn Painter, viewport: Viewport) {
        painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));
        painter.fill_rect(0.0, 0.0, viewport.css_width, viewport.css_height, Rgba::rgba(VEIL, 120));
        let modal = self.modal_geom(viewport);
        painter.set_transform(modal.local_to_backing(viewport.dpr));
        painter.fill_rounded_rect(0.0, 6.0, PANEL_W, PANEL_H, 18.0, Rgba::rgba(0x000000, 40));
        painter.fill_rounded_rect(0.0, 0.0, PANEL_W, PANEL_H, 18.0, Rgba::rgb(PANEL));
        painter.stroke_rounded_rect(0.0, 0.0, PANEL_W, PANEL_H, 18.0, Rgba::rgb(PANEL_EDGE), StrokeStyle::solid(1.0));
        for w in self.menu_widgets() {
            self.draw_widget(painter, &w);
        }
        painter.set_transform(Affine2d::IDENTITY);
    }

    fn draw_widget(&self, painter: &mut dyn Painter, w: &W) {
        match w {
            W::Label { x, y, w, text, size, bold, color, align } => {
                draw_fitted_text(painter, text, *x, *y, *w, TextStyle { size_px: *size, weight_bold: *bold, color: Rgba::rgb(*color), align: *align, baseline: TextBaseline::Middle });
            }
            W::Boxed { r, fill, edge, radius } => {
                painter.fill_rounded_rect(r.x, r.y, r.w, r.h, *radius, Rgba::rgb(*fill));
                if let Some(e) = edge {
                    painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, *radius, Rgba::rgb(*e), StrokeStyle::solid(1.0));
                }
            }
            W::Mark { r, rgb } => painter.fill_rounded_rect(r.x, r.y, r.w, r.h, r.w.min(r.h) * 0.5, Rgba::rgb(*rgb)),
            W::Button { r, hit, text, sub, look, icon } => {
                let hovered = hit.is_some() && self.hovered_hit == *hit;
                draw_button(painter, *r, text, sub, *look, *icon, hovered, hit.is_some());
            }
            W::Row { r, hit, title, desc, ctl } => {
                let hovered = hit.is_some() && self.hovered_hit == *hit;
                painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(if hovered { CARD_HOVER } else { CARD }));
                let has_desc = !desc.is_empty();
                let ty = if has_desc { r.y + 16.0 } else { r.y + r.h * 0.5 };
                draw_fitted_text(painter, title, r.x + 16.0, ty, 300.0, text_style(16.0, true, TEXT, TextAlign::Left));
                if has_desc {
                    draw_fitted_text(painter, desc, r.x + 16.0, r.y + 35.0, 380.0, text_style(13.5, false, TEXT_SUB, TextAlign::Left));
                }
                match ctl {
                    RowCtl::Switch(on) => draw_switch(painter, r.x + r.w - 70.0, r.y + r.h * 0.5, *on),
                    RowCtl::Cycle(value) => {
                        let c = UiRect::new(r.x + r.w - 208.0, r.y + 8.0, 196.0, r.h - 16.0);
                        draw_button(painter, c, value, "", Look::Cycle, None, hovered, true);
                    }
                    RowCtl::Action(text) => {
                        let c = UiRect::new(r.x + r.w - 128.0, r.y + 8.0, 116.0, r.h - 16.0);
                        draw_button(painter, c, text, "", Look::Secondary, None, hovered, true);
                    }
                    RowCtl::Stepper { dec, inc, value, dec_on, inc_on } => {
                        self.draw_stepper(painter, row_stepper_rect(*r), *dec, *inc, value, *dec_on, *inc_on);
                    }
                }
            }
            W::Stepper { r, dec, inc, value, dec_on, inc_on } => self.draw_stepper(painter, *r, *dec, *inc, value, *dec_on, *inc_on),
            W::Field { r, id, value, placeholder, editable } => {
                let focused = *editable && self.focused_field == Some(*id);
                let hovered = *editable && self.hovered_hit == Some(UiHit::LobbyFocusField(*id));
                let fill = if *editable { PANEL } else { CARD };
                let edge = if focused { INK } else if hovered { TEXT_MUTED } else { CARD_EDGE };
                painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 8.0, Rgba::rgb(fill));
                painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, 8.0, Rgba::rgb(edge), StrokeStyle::solid(if focused { 2.0 } else { 1.0 }));
                if !focused {
                    let (text, color) = if value.is_empty() { (*placeholder, TEXT_MUTED) } else { (value.as_str(), if *editable { TEXT } else { TEXT_SUB }) };
                    draw_fitted_text(painter, text, r.x + 10.0, r.y + r.h * 0.5, r.w - 20.0, text_style(15.0, false, color, TextAlign::Left));
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_stepper(&self, painter: &mut dyn Painter, r: UiRect, dec: UiHit, inc: UiHit, value: &str, dec_on: bool, inc_on: bool) {
        painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 9.0, Rgba::rgb(PANEL));
        painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, 9.0, Rgba::rgb(CARD_EDGE), StrokeStyle::solid(1.0));
        let (d, i) = stepper_rects(r);
        for (b, hit, on, sign) in [(d, dec, dec_on, "－"), (i, inc, inc_on, "＋")] {
            let hovered = on && self.hovered_hit == Some(hit);
            painter.fill_rounded_rect(b.x + 2.0, b.y + 2.0, b.w - 4.0, b.h - 4.0, 7.0, Rgba::rgb(if hovered { CARD_HOVER } else { CARD }));
            let (cx, cy) = b.center();
            draw_fitted_text(painter, sign, cx, cy, b.w, text_style(18.0, true, if on { TEXT } else { OFF }, TextAlign::Center));
        }
        let (cx, cy) = r.center();
        draw_fitted_text(painter, value, cx, cy, r.w - 2.0 * r.h, text_style(16.0, true, TEXT, TextAlign::Center));
    }
}

fn menu_header(v: &mut Vec<W>, title: &str, keys: bool) {
    button(v, UiRect::new(16.0, 14.0, 96.0, 36.0), Some(UiHit::MenuBack), "‹ 返回", Look::Ghost);
    label(v, 128.0, 32.0, 400.0, title, 24.0, true, TEXT);
    button(v, UiRect::new(PANEL_W - 16.0 - 150.0, 14.0, 150.0, 36.0), Some(UiHit::DuelResumeMatch), if keys { "继续　Esc" } else { "继续" }, Look::Secondary);
    v.push(W::Boxed { r: UiRect::new(16.0, 60.0, PANEL_W - 32.0, 1.0), fill: PANEL_EDGE, edge: None, radius: 0.0 });
}

const fn text_style(size: f32, bold: bool, color: u32, align: TextAlign) -> TextStyle {
    TextStyle { size_px: size, weight_bold: bold, color: Rgba::rgb(color), align, baseline: TextBaseline::Middle }
}

fn draw_switch(painter: &mut dyn Painter, x: f32, cy: f32, on: bool) {
    let (w, h) = (54.0, 30.0);
    painter.fill_rounded_rect(x, cy - h * 0.5, w, h, h * 0.5, Rgba::rgb(if on { INK } else { CARD_EDGE }));
    let knob_x = if on { x + w - h * 0.5 } else { x + h * 0.5 };
    painter.fill_circle(knob_x, cy, h * 0.5 - 3.5, Rgba::rgb(PANEL));
}

#[allow(clippy::too_many_arguments)]
fn draw_button(painter: &mut dyn Painter, r: UiRect, text: &str, sub: &str, look: Look, icon: Option<Icon>, hovered: bool, enabled: bool) {
    let dim = |c: u32| if enabled { c } else { OFF };
    match look {
        Look::Primary => {
            let fill = if !enabled { CARD } else if hovered { INK_HOVER } else { INK };
            painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 12.0, Rgba::rgb(fill));
            let ink = if enabled { PANEL } else { OFF };
            let mut tx = r.x + r.w * 0.5;
            let mut align = TextAlign::Center;
            if let Some(ic) = icon {
                draw_icon(painter, ic, r.x + 40.0, r.y + r.h * 0.5, 30.0, ink);
                tx = r.x + 74.0;
                align = TextAlign::Left;
            }
            if sub.is_empty() {
                draw_fitted_text(painter, text, tx, r.y + r.h * 0.5, r.w - 24.0, text_style(19.0, true, ink, align));
            } else {
                draw_fitted_text(painter, text, tx, r.y + r.h * 0.38, r.w - 90.0, text_style(26.0, true, ink, align));
                draw_fitted_text(painter, sub, tx, r.y + r.h * 0.72, r.w - 90.0, text_style(14.0, false, if enabled { 0xC9CDD3 } else { OFF }, align));
            }
        }
        Look::Secondary | Look::Cycle => {
            painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(if hovered { CARD_HOVER } else { CARD }));
            painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(if hovered { TEXT_MUTED } else { CARD_EDGE }), StrokeStyle::solid(1.0));
            let cycle = look == Look::Cycle;
            let mut tx = r.x + r.w * 0.5;
            let mut align = TextAlign::Center;
            let mut room = r.w - 20.0;
            if let Some(ic) = icon {
                draw_icon(painter, ic, r.x + 24.0, r.y + r.h * 0.5, 18.0, dim(TEXT_SUB));
                tx = r.x + 44.0;
                align = TextAlign::Left;
                room = r.w - 54.0;
            } else if cycle {
                tx = r.x + 14.0;
                align = TextAlign::Left;
                room = r.w - 40.0;
            }
            if sub.is_empty() {
                draw_fitted_text(painter, text, tx, r.y + r.h * 0.5, room, text_style(15.5, true, dim(TEXT), align));
            } else {
                draw_fitted_text(painter, text, tx, r.y + r.h * 0.5, room - 40.0, text_style(16.5, true, dim(TEXT), align));
                draw_fitted_text(painter, sub, r.x + r.w - 14.0, r.y + r.h * 0.5, 60.0, text_style(13.5, false, TEXT_MUTED, TextAlign::Right));
            }
            if cycle && enabled {
                // Two small arrows: this value changes on each click.
                let cx = r.x + r.w - 18.0;
                let cy = r.y + r.h * 0.5;
                painter.fill_polygon(&[(cx - 4.0, cy - 3.0), (cx + 4.0, cy - 3.0), (cx, cy - 8.0)], Rgba::rgb(TEXT_SUB));
                painter.fill_polygon(&[(cx - 4.0, cy + 3.0), (cx + 4.0, cy + 3.0), (cx, cy + 8.0)], Rgba::rgb(TEXT_SUB));
            }
        }
        Look::Ghost => {
            if hovered {
                painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(CARD));
            }
            painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(CARD_EDGE), StrokeStyle::solid(1.0));
            let (cx, cy) = r.center();
            draw_fitted_text(painter, text, cx, cy, r.w - 16.0, text_style(15.0, true, if !enabled { OFF } else if hovered { TEXT } else { TEXT_SUB }, TextAlign::Center));
        }
        Look::Tile(key) => {
            painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 14.0, Rgba::rgb(if hovered { CARD_HOVER } else { CARD }));
            painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, 14.0, Rgba::rgb(if hovered { INK } else { CARD_EDGE }), StrokeStyle::solid(if hovered { 2.0 } else { 1.0 }));
            if let Some(ic) = icon {
                draw_icon(painter, ic, r.x + 34.0, r.y + 36.0, 34.0, TEXT);
            }
            if key != ' ' {
                let k = key.to_string();
                painter.fill_rounded_rect(r.x + r.w - 32.0, r.y + 12.0, 20.0, 20.0, 5.0, Rgba::rgb(PANEL));
                draw_fitted_text(painter, &k, r.x + r.w - 22.0, r.y + 22.0, 18.0, text_style(13.0, true, TEXT_MUTED, TextAlign::Center));
            }
            draw_fitted_text(painter, text, r.x + 16.0, r.y + 76.0, r.w - 24.0, text_style(19.0, true, TEXT, TextAlign::Left));
            draw_fitted_text(painter, sub, r.x + 16.0, r.y + 99.0, r.w - 24.0, text_style(13.5, false, TEXT_SUB, TextAlign::Left));
        }
        Look::Pick(chosen) => {
            let fill = if chosen { PANEL } else if hovered { CARD_HOVER } else { CARD };
            let edge = if chosen { INK } else if hovered { TEXT_MUTED } else { CARD_EDGE };
            painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 14.0, Rgba::rgb(fill));
            painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, 14.0, Rgba::rgb(edge), StrokeStyle::solid(if chosen { 2.5 } else { 1.0 }));
            if let Some(ic) = icon {
                draw_icon(painter, ic, r.x + 30.0, r.y + 32.0, 30.0, if chosen { INK } else { TEXT_SUB });
            }
            if chosen {
                painter.fill_circle(r.x + r.w - 22.0, r.y + 22.0, 11.0, Rgba::rgb(INK));
                painter.stroke_polyline(
                    &[(r.x + r.w - 27.0, r.y + 22.0), (r.x + r.w - 23.0, r.y + 26.0), (r.x + r.w - 16.0, r.y + 18.0)],
                    false,
                    Rgba::rgb(PANEL),
                    StrokeStyle::round(2.4),
                );
            }
            draw_fitted_text(painter, text, r.x + 16.0, r.y + 70.0, r.w - 24.0, text_style(18.0, true, TEXT, TextAlign::Left));
            for (i, line) in sub.lines().enumerate() {
                draw_fitted_text(painter, line, r.x + 16.0, r.y + 96.0 + i as f32 * 20.0, r.w - 24.0, text_style(13.5, false, TEXT_SUB, TextAlign::Left));
            }
        }
        Look::Seg(chosen) => {
            let fill = if chosen { INK } else if hovered { CARD_HOVER } else { CARD };
            painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(fill));
            if !chosen {
                painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(CARD_EDGE), StrokeStyle::solid(1.0));
            }
            let (cx, cy) = r.center();
            draw_fitted_text(painter, text, cx, cy, r.w - 12.0, text_style(15.5, true, if chosen { PANEL } else { TEXT }, TextAlign::Center));
        }
        Look::Chip(rgb) => {
            // A team: plain white pill, the team's colour only in its dot.
            painter.fill_rounded_rect(r.x, r.y, r.w, r.h, r.h * 0.5, Rgba::rgb(PANEL));
            painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, r.h * 0.5, Rgba::rgb(if hovered { TEXT_MUTED } else { CARD_EDGE }), StrokeStyle::solid(1.0));
            let dot = (r.h * 0.2).clamp(4.0, 7.0);
            painter.fill_circle(r.x + r.h * 0.5 + 2.0, r.y + r.h * 0.5, dot, Rgba::rgb(rgb));
            let (cx, cy) = r.center();
            draw_fitted_text(painter, text, cx + dot, cy, r.w - r.h - 8.0, text_style(15.0, true, dim(TEXT), TextAlign::Center));
        }
        Look::ListRow(active) => {
            painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(if hovered { CARD_HOVER } else { CARD }));
            painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(if active { INK } else { CARD_EDGE }), StrokeStyle::solid(if active { 2.0 } else { 1.0 }));
            let mut tx = r.x + 14.0;
            if let Some(ic) = icon {
                draw_icon(painter, ic, r.x + 24.0, r.y + r.h * 0.5, 18.0, TEXT_SUB);
                tx = r.x + 46.0;
            }
            draw_fitted_text(painter, text, tx, r.y + r.h * 0.5, r.w * 0.5, text_style(16.0, true, TEXT, TextAlign::Left));
            draw_fitted_text(painter, sub, r.x + r.w * 0.58, r.y + r.h * 0.5, r.w * 0.24, text_style(13.5, false, TEXT_SUB, TextAlign::Left));
            let (tag, color) = match (icon, active) {
                (Some(Icon::Replay), _) => ("播放 ▶", TEXT),
                (_, true) => ("使用中", TEXT),
                _ => ("选用", TEXT_SUB),
            };
            draw_fitted_text(painter, tag, r.x + r.w - 16.0, r.y + r.h * 0.5, 90.0, text_style(15.0, true, color, TextAlign::Right));
        }
        Look::Section(open) => {
            if open {
                painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(CARD));
                painter.fill_rounded_rect(r.x, r.y + 8.0, 4.0, r.h - 16.0, 2.0, Rgba::rgb(INK));
            } else if hovered {
                painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 10.0, Rgba::rgb(CARD));
            }
            draw_fitted_text(painter, text, r.x + 18.0, r.y + r.h * 0.5, r.w - 24.0, text_style(16.5, true, if open { TEXT } else { TEXT_SUB }, TextAlign::Left));
        }
    }
}

/// Small line-art icons, centred on `(cx, cy)` within a `size` box.
pub(super) fn draw_icon(painter: &mut dyn Painter, icon: Icon, cx: f32, cy: f32, size: f32, rgb: u32) {
    let s = size / 24.0;
    let c = Rgba::rgb(rgb);
    let line = StrokeStyle::round(2.0 * s);
    let tank = |painter: &mut dyn Painter, x: f32, y: f32, k: f32, facing: f32, col: Rgba| {
        painter.fill_rounded_rect(x - 6.0 * k, y - 4.5 * k, 12.0 * k, 9.0 * k, 2.0 * k, col);
        painter.fill_circle(x, y, 3.2 * k, Rgba::rgb(CARD));
        painter.fill_circle(x, y, 2.4 * k, col);
        painter.stroke_line(x, y, x + facing * 8.5 * k, y, col, StrokeStyle::round(2.2 * k));
    };
    match icon {
        Icon::Play => painter.fill_polygon(&[(cx - 6.0 * s, cy - 8.0 * s), (cx + 9.0 * s, cy), (cx - 6.0 * s, cy + 8.0 * s)], c),
        Icon::Tanks => {
            tank(painter, cx - 5.5 * s, cy + 4.0 * s, s * 0.85, 1.0, c);
            tank(painter, cx + 5.5 * s, cy - 5.0 * s, s * 0.85, -1.0, c);
        }
        Icon::Team => {
            // Two teams of two: filled and hollow dots.
            for (dx, dy, filled) in [(-6.0, -5.0, true), (-6.0, 5.0, true), (6.0, -5.0, false), (6.0, 5.0, false)] {
                if filled {
                    painter.fill_circle(cx + dx * s, cy + dy * s, 4.2 * s, c);
                } else {
                    painter.stroke_circle(cx + dx * s, cy + dy * s, 3.4 * s, c, StrokeStyle::solid(1.8 * s));
                }
            }
        }
        Icon::Online => {
            painter.stroke_circle(cx, cy, 9.0 * s, c, line);
            painter.stroke_line(cx - 9.0 * s, cy, cx + 9.0 * s, cy, c, line);
            painter.stroke_polyline(&[(cx, cy - 9.0 * s), (cx - 4.5 * s, cy), (cx, cy + 9.0 * s)], false, c, line);
            painter.stroke_polyline(&[(cx, cy - 9.0 * s), (cx + 4.5 * s, cy), (cx, cy + 9.0 * s)], false, c, line);
        }
        Icon::Replay => {
            painter.stroke_circle(cx, cy, 9.0 * s, c, line);
            painter.fill_polygon(&[(cx - 3.0 * s, cy - 5.0 * s), (cx + 5.5 * s, cy), (cx - 3.0 * s, cy + 5.0 * s)], c);
        }
        Icon::Gear => {
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                painter.stroke_line(cx + a.cos() * 6.0 * s, cy + a.sin() * 6.0 * s, cx + a.cos() * 10.0 * s, cy + a.sin() * 10.0 * s, c, StrokeStyle::round(3.2 * s));
            }
            painter.stroke_circle(cx, cy, 6.5 * s, c, StrokeStyle::round(2.6 * s));
        }
        Icon::Fullscreen => {
            let (a, b) = (9.0 * s, 4.0 * s);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                painter.stroke_polyline(
                    &[(cx + sx * a, cy + sy * (a - b)), (cx + sx * a, cy + sy * a), (cx + sx * (a - b), cy + sy * a)],
                    false,
                    c,
                    line,
                );
            }
        }
        Icon::Rotate => {
            painter.stroke_rounded_rect(cx - 10.0 * s, cy - 6.0 * s, 20.0 * s, 12.0 * s, 2.5 * s, c, line);
            painter.fill_circle(cx + 7.0 * s, cy, 1.2 * s, c);
            let pts: Vec<(f32, f32)> = (0..=8)
                .map(|k| {
                    let a = 3.6 + k as f32 * 0.22;
                    (cx + 2.0 * s + a.cos() * 10.0 * s, cy + 2.0 * s + a.sin() * 10.0 * s)
                })
                .collect();
            painter.stroke_polyline(&pts, false, c, StrokeStyle::round(1.6 * s));
        }
        Icon::Restart => {
            let pts: Vec<(f32, f32)> = (0..=12)
                .map(|k| {
                    let a = -0.6 + k as f32 * 0.42;
                    (cx + a.cos() * 8.0 * s, cy + a.sin() * 8.0 * s)
                })
                .collect();
            painter.stroke_polyline(&pts, false, c, line);
            let (ex, ey) = pts[0];
            painter.fill_polygon(&[(ex - 4.0 * s, ey - 4.5 * s), (ex + 4.0 * s, ey - 3.0 * s), (ex, ey + 2.5 * s)], c);
        }
        Icon::Person => {
            painter.fill_circle(cx, cy - 4.5 * s, 4.5 * s, c);
            painter.fill_rounded_rect(cx - 8.0 * s, cy + 2.0 * s, 16.0 * s, 8.0 * s, 4.0 * s, c);
        }
        Icon::Robot => {
            painter.fill_rounded_rect(cx - 8.0 * s, cy - 6.0 * s, 16.0 * s, 13.0 * s, 3.0 * s, c);
            painter.fill_circle(cx - 3.5 * s, cy, 1.8 * s, Rgba::rgb(PANEL));
            painter.fill_circle(cx + 3.5 * s, cy, 1.8 * s, Rgba::rgb(PANEL));
            painter.stroke_line(cx, cy - 6.0 * s, cx, cy - 10.0 * s, c, line);
        }
        Icon::Eye => {
            painter.stroke_polyline(
                &[(cx - 10.0 * s, cy), (cx - 5.0 * s, cy - 5.5 * s), (cx + 5.0 * s, cy - 5.5 * s), (cx + 10.0 * s, cy), (cx + 5.0 * s, cy + 5.5 * s), (cx - 5.0 * s, cy + 5.5 * s)],
                true,
                c,
                line,
            );
            painter.fill_circle(cx, cy, 3.0 * s, c);
        }
    }
}

/// The small menu button left on the battle screen: a faint `☰` that only lights up
/// under the mouse, so the battle and the side cards keep all the room.
pub(super) fn draw_menu_button(painter: &mut dyn Painter, r: UiRect, hovered: bool, touch: bool) {
    let alpha = if hovered { 235 } else if touch { 120 } else { 70 };
    painter.fill_rounded_rect(r.x, r.y, r.w, r.h, r.h * 0.5, Rgba::rgba(0x151B26, alpha));
    let ink = Rgba::rgba(0xFFFFFF, if hovered { 255 } else if touch { 200 } else { 150 });
    let (cx, cy) = r.center();
    let half = r.h * 0.22;
    for k in [-1.0_f32, 0.0, 1.0] {
        painter.stroke_line(cx - half, cy + k * half * 0.75, cx + half, cy + k * half * 0.75, ink, StrokeStyle::round((r.h * 0.07).max(1.5)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_replay_titles_read_as_plain_chinese() {
        assert_eq!(friendly_replay_title("[本机] local 1v1 laika r1"), "单挑 Laika · 第 1 局");
        assert_eq!(friendly_replay_title("[本机] local 8p team r2"), "8 人团队战 · 第 2 局");
        assert_eq!(friendly_replay_title("[本机] local 3p ffa r1"), "3 人混战 · 第 1 局");
        assert_eq!(friendly_replay_title("[本机] srv abcd r4 partial"), "联机房间 abcd · 第 4 局（没打完）");
        assert_eq!(friendly_replay_title("示例对局"), "示例对局");
    }
}
