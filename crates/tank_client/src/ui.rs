//! Light-4399 arcade UI shell and multi-mode client coordinator (`ClientApp`):
//! - Three seamless runtime modes: `"local"` (`GameSession`), `"online_lobby"` / `"online_match"`
//!   (`NetClient` + `T0.5` `AutoRoomPlan` for elite/community server bots), and `"replay"`
//!   (`ReplayPlayer` with 100-tick keyframes, `G` Endgame Takeover, and `Backspace` bit-exact restore)
//! - Right-side 9-button quick rail (`RailGeometry`, safe-area & `rail_scale` aware)
//! - Centered `760x540` floating 4-tab modal (`Tab 1` 原版 1v1 + AI selector, `Tab 2` 2-8P Free Team
//!   Builder & Online WebSocket Lobby with 3 IME-anchored fields, `Tab 3` 2-column Battle/Audio/Touch
//!   Settings with zero-`serde` JSON persistence, `Tab 4` Replay & Skin/Sound Mod Workshop)
//! - Mobile touch virtual joystick, 9-tap fire latch, visual layout editor, and haptic/landscape hooks.
//! - Strictly NO tank spectator trails (`LabelMode` 3-state nameplates + top-right Kill Feed only).

use std::borrow::Cow;

use tank_core::{Point, RenderSnapshot, RoundPhase};
use tank_net::{MouseAimInput, RoomConfig, SeatRole};

use crate::audio::{SoundCue, SoundTracker};
use crate::input::KeyCode;
use crate::interpolate::RenderFrame;
use crate::mouse::{MouseMode, MouseTickOutput};
use crate::net_client::{AutoRoomPlan, NetClient, NetConnState, NetOutbound, PortraitEvent};
use crate::portraits::{PortraitKey, PortraitStore, PORTRAIT_SEATS};
use crate::painter::{
    Affine2d, Painter, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
    ARENA_HEIGHT, STAGE_WIDTH,
};
use crate::render::{arena_origin, arena_stage_view, RenderOptions, SceneRenderer, TankColors};
use crate::replay_player::{ReplayBarAction, ReplayPlayer};
use crate::seat_feed::{self, Said};
use crate::session::{
    count_distinct_factions, or_inputs, team_short_label, DuelPreset, FramePacing, GameSession,
    MatchSetup, SlotRole,
};
use crate::spectator_hud::{LabelMode, SpectatorHud};
use crate::touch::{
    map_client_to_app_css, SafeAreaInsets, TouchConfig, TouchController, TouchUiAction,
};
use crate::{BusyFrameCounts, RawAssetPack};

/// A replay of one human against Laika keeps the original two-color look.
fn replay_is_laika_1v1(rp: &ReplayPlayer) -> bool {
    let snap = rp.snapshot();
    snap.tanks().len() == 2
        && snap.team_of(0).is_none()
        && snap.team_of(1).is_none()
        && rp
            .player_names()
            .get(1)
            .is_some_and(|n| n.trim().get(..5).is_some_and(|p| p.eq_ignore_ascii_case("laika")))
}

// --- Authentic Light-4399 Arcade Palette (`main@2af1767` baseline) ---

const COL_CARD_BG: u32 = 0xFFFFFF;
const COL_HEADER_BG: u32 = 0xF4F6F9;
const COL_SUB_BG: u32 = 0xF8FAFC;
const COL_RED_4399: u32 = 0xE61919;
const COL_RED_HOVER: u32 = 0xDC2626;
const COL_RED_TINT: u32 = 0xFFF1F2;
const COL_BLUE_ACTION: u32 = 0x1A53FF;
const COL_BLUE_HOVER: u32 = 0x1D4ED8;
const COL_BLUE_TINT: u32 = 0xEFF6FF;
const COL_ORANGE_BRAWL: u32 = 0xEA580C;
const COL_ORANGE_HOVER: u32 = 0xC2410C;
const COL_ORANGE_TINT: u32 = 0xFFF7ED;
const COL_GREEN_OK: u32 = 0x15803D;
const COL_GREEN_TINT: u32 = 0xF0FDF4;
const COL_INK_DARK: u32 = 0x1E2430;
const COL_INK_HOVER: u32 = 0x2D3648;
const COL_TEXT_MAIN: u32 = 0x181C24;
const COL_TEXT_SUB: u32 = 0x475569;
const COL_TEXT_MUTED: u32 = 0x64748B;
const COL_BORDER: u32 = 0xCBD5E1;
const COL_BORDER_SOFT: u32 = 0xE2E8F0;
const COL_WARM_BG: u32 = 0xFFFBEB;
const COL_WARM_BORDER: u32 = 0xFDE68A;
const COL_WARM_TITLE: u32 = 0x92400E;
const COL_WARM_TEXT: u32 = 0x78350F;

const MODAL_LOGICAL_W: f32 = 760.0;
const MODAL_LOGICAL_H: f32 = 540.0;
const SEED_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const DEFAULT_WS_URL: &str = "ws://127.0.0.1:18080";
const BUILTIN_PACK_ID: &str = "4399_original";
const ONLINE_INPUT_TICK_MS: f64 = 40.0;
const TOAST_DURATION_MS: f64 = 2800.0;
const MAX_ONLINE_MEMORY_REPLAYS: usize = 12;

const FIELD_ID_WS_URL: u8 = 1;
const FIELD_ID_ROOM_ID: u8 = 2;
const FIELD_ID_NICKNAME: u8 = 3;

const EXTRA_BIT_BACKSPACE: u8 = 1 << 0;
const EXTRA_BIT_KEY_Z: u8 = 1 << 1;
const EXTRA_BIT_F11: u8 = 1 << 2;
const EXTRA_BIT_BRACKET_L: u8 = 1 << 3;
const EXTRA_BIT_BRACKET_R: u8 = 1 << 4;

#[derive(Clone, Debug, PartialEq)]
pub struct ImeFocusSpec {
    pub field_id: u8,
    pub css_x: f32,
    pub css_y: f32,
    pub css_w: f32,
    pub css_h: f32,
    pub value: String,
    pub max_chars: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HostCommand {
    WsConnect { ws_url: String },
    WsSendBinary(Vec<u8>),
    WsDisconnect,
    CopyText(String),
    OpenReplayFilePicker,
    DownloadReplay { filename: String, bytes: std::sync::Arc<[u8]> },
    UploadAutoReplay { tag: String, bytes: std::sync::Arc<[u8]> },
    FetchReplayUrl { url: String, title: String },
    RefreshServerCatalogs,
    SelectSkinPack { id: String, base_url: String },
    SelectSoundPack { id: String, base_url: String },
    SavePreferencesJson(String),
    SetAudioVolume { muted: bool, volume: f32 },
    ToggleFullscreen,
    ToggleMobileLandscape,
    RequestForceLandscape(bool),
    TriggerHapticMs(u32),
    /// Let the player choose a picture for this seat. The shell crops it to an upright
    /// picture, then calls [`ClientApp::portrait_picked`].
    PickPortrait { key: PortraitKey },
    /// Turn saved or received picture bytes into a bitmap, then call
    /// [`ClientApp::portrait_decoded`].
    DecodePortrait { key: PortraitKey, generation: u32, bytes: std::sync::Arc<[u8]> },
    /// Keep this local seat's picture across visits; empty bytes delete it.
    SavePortrait { seat: u8, bytes: std::sync::Arc<[u8]> },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuTab {
    #[default]
    Duel,
    Multi,
    Settings,
    Replay,
}

impl MenuTab {
    pub const ALL: [Self; 4] = [Self::Duel, Self::Multi, Self::Settings, Self::Replay];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Duel => "原版 1v1",
            Self::Multi => "多人/联机",
            Self::Settings => "对战设置",
            Self::Replay => "回放工坊",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerCursor {
    Default,
    Pointer,
    Hidden,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum MultiSubTab {
    #[default]
    FreeBuilder,
    OnlineLobby,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuilderTemplate {
    RedBlue2v2,
    RedBlue3v3,
    RedBlue4v4,
    Challenge1v3,
    AllFfa,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuilderControl {
    Human(u8), // 0 = 1P, 1 = 2P, 2 = 3P
    Bot(u8),   // 0 = Laika, 1..=4 = Builtin Elite, 10.. = Community Bot
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BuilderSeat {
    control: BuilderControl,
    team: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BotCatalogItem {
    kind: u8,
    id: String,
    name: String,
    title: String,
    available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ModPackItem {
    id: String,
    name: String,
    author: String,
    base_url: String,
    builtin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ServerReplayItem {
    file: String,
    title: String,
    subtitle: String,
    url: String,
}

#[derive(Clone, Debug)]
struct MemoryReplayEntry {
    title: String,
    subtitle: String,
    filename: String,
    bytes: std::sync::Arc<[u8]>,
}

#[derive(Clone, Copy, Debug)]
struct UiRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl UiRect {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    #[inline]
    fn center(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RailButton {
    ToggleMenu,
    PickDuel,
    Restart,
    ToggleBrawl,
    SpawnCrate,
    CycleMouse,
    ToggleAudio,
    CyclePacing,
    OpenSettings,
}

const RAIL_BUTTONS: [RailButton; 9] = [
    RailButton::ToggleMenu,
    RailButton::PickDuel,
    RailButton::Restart,
    RailButton::ToggleBrawl,
    RailButton::SpawnCrate,
    RailButton::CycleMouse,
    RailButton::ToggleAudio,
    RailButton::CyclePacing,
    RailButton::OpenSettings,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UiHit {
    Rail(RailButton),
    OnlineSyncSnapshot,
    ModalClose,
    ModalTab(MenuTab),
    // Tab 1: Duel
    DuelPresetCard(DuelPreset),
    DuelCycleAiKind,
    DuelToggleBrawl,
    DuelToggleLargeMaze,
    DuelCycleMouse,
    DuelStartMatch,
    DuelResumeMatch,
    // Tab 2: Multi (Sub-tab switcher)
    MultiSwitchSubTab(MultiSubTab),
    // Tab 2A: Free 2-8P Builder
    BuilderCountDec,
    BuilderCountInc,
    BuilderApplyTemplate(BuilderTemplate),
    BuilderSeatControl(usize),
    BuilderSeatTeam(usize),
    BuilderActivateSeat(usize),
    BuilderToggleBrawl,
    BuilderToggleLargeMaze,
    BuilderStartMatch,
    // Tab 2B: Online Lobby
    LobbyFocusField(u8),
    LobbyToggleRole,
    LobbyConnectOrDisconnect,
    LobbyCopyInvite,
    LobbySeatTeam(usize),
    LobbyCycleAddBotKind,
    LobbyHostAddBot,
    LobbyHostRemoveBot,
    LobbyHostCapDec,
    LobbyHostCapInc,
    LobbyHostToggleBrawl,
    LobbyHostToggleLargeMaze,
    LobbyToggleReady,
    LobbyHostStartMatch,
    // Tab 3: Settings (2-column grid)
    SettingsCycleMouse,
    SettingsBulletsDec,
    SettingsBulletsInc,
    SettingsCrateMaxDec,
    SettingsCrateMaxInc,
    SettingsCycleCrateSpeed,
    SettingsToggleSmoothCollision,
    SettingsCycleTouchMode,
    SettingsToggleFloatingStick,
    SettingsCyclePacing,
    SettingsCycleLabelMode,
    SettingsToggleMute,
    SettingsVolumeDec,
    SettingsVolumeInc,
    SettingsToggleSkin,
    SettingsToggleProbes,
    SettingsToggleTouchPinned,
    SettingsOpenTouchEditor,
    SettingsLandscape,
    SettingsFullscreen,
    // Tab 4: Replay & Mods Workshop
    ReplayImportLocal,
    ReplayExportLatest,
    ReplayRefreshCatalogs,
    ReplayPagePrev,
    ReplayPageNext,
    ReplayPlayRow(usize),
    SkinSelectRow(usize),
    SkinPageCycle,
    SoundSelectRow(usize),
    SoundPageCycle,
}

struct RailGeometry {
    compact: bool,
    scale: f32,
    panel_css: UiRect,
    buttons_css: [(RailButton, UiRect); 9],
}

impl RailGeometry {
    fn compute_ext(viewport: Viewport, safe: SafeAreaInsets, user_rail_scale: f32) -> Self {
        let css_w = viewport.css_width.max(240.0);
        let css_h = viewport.css_height.max(180.0);
        let base_btn_w = 96.0_f32;
        let base_btn_h = 31.0_f32;
        let base_gap = 5.0_f32;
        let base_pad_x = 6.0_f32;
        let base_pad_y = 7.0_f32;
        let base_total_h =
            base_pad_y * 2.0 + (RAIL_BUTTONS.len() as f32) * base_btn_h + 8.0 * base_gap;

        let usable_h = (css_h - safe.top - safe.bottom - 14.0).max(120.0);
        let fit_scale = (usable_h / base_total_h).min(1.28);
        let base_scale = (css_h / 640.0).clamp(0.72, 1.15) * user_rail_scale.clamp(0.65, 1.50);
        let scale = base_scale.min(fit_scale).max(0.36);

        let panel_w = (base_btn_w + base_pad_x * 2.0) * scale;
        let panel_h = base_total_h * scale;
        let margin_r = (8.0 * scale).max(4.0) + safe.right;
        let panel_x = (css_w - margin_r - panel_w).max(4.0);
        let panel_y = (safe.top + 0.5 * ((css_h - safe.top - safe.bottom) - panel_h)).max(4.0);

        let btn_x = panel_x + base_pad_x * scale;
        let btn_w = base_btn_w * scale;
        let btn_h = base_btn_h * scale;
        let step_y = (base_btn_h + base_gap) * scale;
        let start_y = panel_y + base_pad_y * scale;

        let buttons_css = std::array::from_fn(|idx| {
            let y = start_y + (idx as f32) * step_y;
            (RAIL_BUTTONS[idx], UiRect::new(btn_x, y, btn_w, btn_h))
        });

        Self {
            compact: false,
            scale,
            panel_css: UiRect::new(panel_x, panel_y, panel_w, panel_h),
            buttons_css,
        }
    }

    #[cfg(test)]
    fn compute(viewport: Viewport) -> Self {
        Self::compute_ext(viewport, SafeAreaInsets::default(), 1.0)
    }

    /// Collapse only if the actual right edge of this maze reaches the rail.
    /// In compact mode panel_css is the sole input rectangle, not an invisible 9-button rail.
    fn fit_battle(&mut self, viewport: Viewport, safe: SafeAreaInsets, snapshot: &RenderSnapshot) {
        // Battle layout with player columns: the menu is a single button in the right
        // column header, so no control sits on top of the maze or a player card.
        if let Some(side) = crate::render::layout::side_layout(viewport, snapshot) {
            self.compact = true;
            let head = side.right_header;
            let h = (30.0 * self.scale).max(20.0).min(head.h.max(18.0));
            let w = (90.0 * self.scale).max(56.0).min(head.w);
            let x = (head.right() - w).min(viewport.css_width - safe.right - w).max(0.0);
            let y = (head.y + 0.5 * (head.h - h)).max(safe.top);
            self.panel_css = UiRect::new(x, y, w, h);
            return;
        }
        let (right, bottom) = crate::render::arena_css_edges(snapshot, viewport);
        if self.panel_css.x >= right + 2.0 {
            return;
        }
        self.compact = true;
        let h = (30.0 * self.scale).max(20.0);
        let w = (90.0 * self.scale).max(56.0);
        let x = (viewport.css_width - safe.right - w - 4.0).max(0.0);
        let y = (viewport.css_height - safe.bottom - h - 4.0).max(bottom + 2.0);
        self.panel_css = UiRect::new(x, y, w, h.min((viewport.css_height - y).max(0.0)));
    }

    fn hit_test(&self, css_x: f32, css_y: f32) -> Option<RailButton> {
        if self.compact {
            return self.panel_css.contains(css_x, css_y).then_some(RailButton::ToggleMenu);
        }
        if !self.panel_css.contains(css_x, css_y) {
            return None;
        }
        self.buttons_css
            .iter()
            .find_map(|&(btn, rect)| rect.contains(css_x, css_y).then_some(btn))
    }
}

struct ModalGeometry {
    scale: f32,
    card_css: UiRect,
}

impl ModalGeometry {
    fn compute_ext(viewport: Viewport, safe: SafeAreaInsets, user_rail_scale: f32, mobile_settings: bool) -> Self {
        let css_w = viewport.css_width.max(240.0);
        let css_h = viewport.css_height.max(180.0);
        let rail = RailGeometry::compute_ext(viewport, safe, user_rail_scale);
        let left_bound = (safe.left + 10.0).max(10.0);
        let avail_w = (rail.panel_css.x - left_bound - 10.0).max(if mobile_settings { 1.0 } else { 160.0 });
        let avail_h = (css_h - safe.top - safe.bottom - 20.0).max(130.0);
        // The desktop minimum can push a narrow portrait dialog under its own rail.
        let min_scale = if mobile_settings { 0.01 } else { 0.28 };
        let scale = (avail_w / MODAL_LOGICAL_W)
            .min(avail_h / MODAL_LOGICAL_H)
            .clamp(min_scale, 1.15);
        let w = MODAL_LOGICAL_W * scale;
        let h = MODAL_LOGICAL_H * scale;
        let x = (0.5 * (css_w - w))
            .min(rail.panel_css.x - 8.0 - w)
            .max(left_bound);
        let y = (safe.top + 0.5 * ((css_h - safe.top - safe.bottom) - h)).max(6.0);
        Self {
            scale,
            card_css: UiRect::new(x, y, w, h),
        }
    }

    #[cfg(test)]
    fn compute(viewport: Viewport) -> Self {
        Self::compute_ext(viewport, SafeAreaInsets::default(), 1.0, false)
    }

    #[inline]
    fn css_to_local(&self, css_x: f32, css_y: f32) -> (f32, f32) {
        let inv = 1.0 / self.scale.max(1e-4);
        (
            (css_x - self.card_css.x) * inv,
            (css_y - self.card_css.y) * inv,
        )
    }

    #[inline]
    fn local_rect_to_css(&self, r: UiRect) -> UiRect {
        UiRect::new(
            self.card_css.x + r.x * self.scale,
            self.card_css.y + r.y * self.scale,
            r.w * self.scale,
            r.h * self.scale,
        )
    }

    #[inline]
    fn local_to_backing(&self, dpr: f32) -> Affine2d {
        let s = self.scale * dpr;
        Affine2d::from_row(
            s,
            0.0,
            0.0,
            s,
            self.card_css.x * dpr,
            self.card_css.y * dpr,
        )
    }
}

// --- Modal Local Layout Constants (`760 x 540` coordinate space) ---

const MODAL_CLOSE_RECT: UiRect = UiRect::new(668.0, 14.0, 74.0, 34.0);

// Tab 1 (`原版 1v1`)
const DUEL_START_RECT: UiRect = UiRect::new(22.0, 426.0, 452.0, 52.0);
const DUEL_RESUME_RECT: UiRect = UiRect::new(490.0, 426.0, 248.0, 52.0);
const DUEL_AI_SELECTOR_RECT: UiRect = UiRect::new(490.0, 272.0, 248.0, 70.0);
const DUEL_RULE_BRAWL_RECT: UiRect = UiRect::new(34.0, 365.0, 224.0, 36.0);
const DUEL_RULE_MAZE_RECT: UiRect = UiRect::new(270.0, 365.0, 208.0, 36.0);
const DUEL_RULE_MOUSE_RECT: UiRect = UiRect::new(490.0, 365.0, 236.0, 36.0);

// Tab 2 (`多人/联机`)
const MULTI_SUBTAB_BUILDER_RECT: UiRect = UiRect::new(22.0, 70.0, 236.0, 30.0);
const MULTI_SUBTAB_ONLINE_RECT: UiRect = UiRect::new(266.0, 70.0, 208.0, 30.0);

// Tab 2A (`本地/AI 自由编队 2-8P`)
const BUILDER_COUNT_DEC_RECT: UiRect = UiRect::new(594.0, 70.0, 34.0, 30.0);
const BUILDER_COUNT_INC_RECT: UiRect = UiRect::new(704.0, 70.0, 34.0, 30.0);
const BUILDER_RULE_BRAWL_RECT: UiRect = UiRect::new(28.0, 370.0, 184.0, 34.0);
const BUILDER_RULE_MAZE_RECT: UiRect = UiRect::new(220.0, 370.0, 166.0, 34.0);
const BUILDER_START_RECT: UiRect = UiRect::new(22.0, 428.0, 452.0, 48.0);
const BUILDER_RESUME_RECT: UiRect = UiRect::new(490.0, 428.0, 248.0, 48.0);

// Tab 2B (`在线联机大厅`)
const LOBBY_FIELD_WS_RECT: UiRect = UiRect::new(22.0, 126.0, 274.0, 32.0);
const LOBBY_FIELD_ROOM_RECT: UiRect = UiRect::new(306.0, 126.0, 126.0, 32.0);
const LOBBY_FIELD_NAME_RECT: UiRect = UiRect::new(442.0, 126.0, 132.0, 32.0);
const LOBBY_ROLE_RECT: UiRect = UiRect::new(584.0, 126.0, 154.0, 32.0);

const LOBBY_CONNECT_RECT: UiRect = UiRect::new(22.0, 166.0, 150.0, 32.0);
const LOBBY_INVITE_RECT: UiRect = UiRect::new(180.0, 166.0, 136.0, 32.0);
const LOBBY_CAP_DEC_RECT: UiRect = UiRect::new(374.0, 166.0, 28.0, 32.0);
const LOBBY_CAP_INC_RECT: UiRect = UiRect::new(458.0, 166.0, 28.0, 32.0);
const LOBBY_BOT_KIND_RECT: UiRect = UiRect::new(496.0, 166.0, 130.0, 32.0);
const LOBBY_ADD_BOT_RECT: UiRect = UiRect::new(632.0, 166.0, 50.0, 32.0);
const LOBBY_REM_BOT_RECT: UiRect = UiRect::new(688.0, 166.0, 50.0, 32.0);

const LOBBY_BRAWL_RECT: UiRect = UiRect::new(22.0, 386.0, 168.0, 32.0);
const LOBBY_MAZE_RECT: UiRect = UiRect::new(198.0, 386.0, 152.0, 32.0);
const LOBBY_READY_RECT: UiRect = UiRect::new(22.0, 430.0, 214.0, 46.0);
const LOBBY_START_RECT: UiRect = UiRect::new(248.0, 430.0, 266.0, 46.0);
const LOBBY_RESUME_RECT: UiRect = UiRect::new(526.0, 430.0, 212.0, 46.0);

// Tab 3 (`对战设置` 2-Column 7-Row Grid)
const SETTINGS_TOUCH_EDITOR_RECT: UiRect = UiRect::new(112.0, 432.0, 256.0, 44.0);
const SETTINGS_RESUME_RECT: UiRect = UiRect::new(392.0, 432.0, 256.0, 44.0);

// On a touchscreen reuse the otherwise keyboard-only footer as four larger targets.
// Draw and hit-test from the same geometry; never grow the nine-button battle rail.
const MOBILE_SETTINGS_FOOTER: [(UiHit, UiRect); 4] = [
    (UiHit::SettingsLandscape, UiRect::new(22.0, 424.0, 170.0, 100.0)),
    (UiHit::SettingsFullscreen, UiRect::new(204.0, 424.0, 170.0, 100.0)),
    (UiHit::SettingsOpenTouchEditor, UiRect::new(386.0, 424.0, 170.0, 100.0)),
    (UiHit::DuelResumeMatch, UiRect::new(568.0, 424.0, 170.0, 100.0)),
];

// Tab 4 (`回放工坊`)
const REPLAY_IMPORT_RECT: UiRect = UiRect::new(22.0, 102.0, 134.0, 32.0);
const REPLAY_EXPORT_RECT: UiRect = UiRect::new(164.0, 102.0, 140.0, 32.0);
const REPLAY_REFRESH_RECT: UiRect = UiRect::new(312.0, 102.0, 114.0, 32.0);
const REPLAY_PREV_PAGE_RECT: UiRect = UiRect::new(22.0, 440.0, 96.0, 34.0);
const REPLAY_NEXT_PAGE_RECT: UiRect = UiRect::new(330.0, 440.0, 96.0, 34.0);
const SKIN_PAGE_RECT: UiRect = UiRect::new(664.0, 76.0, 74.0, 24.0);
const SOUND_PAGE_RECT: UiRect = UiRect::new(664.0, 260.0, 74.0, 24.0);
const WORKSHOP_RESUME_RECT: UiRect = UiRect::new(448.0, 440.0, 290.0, 36.0);

const REPLAY_ROWS_PER_PAGE: usize = 6;
const MOD_ROWS_PER_SECTION: usize = 3;

fn modal_tab_rect(index: usize) -> UiRect {
    let x = 250.0 + (index as f32) * 102.0;
    UiRect::new(x, 14.0, 96.0, 34.0)
}

fn duel_preset_card_rect(index: usize) -> UiRect {
    let col = index % 2;
    let row = index / 2;
    let x = 22.0 + (col as f32) * 232.0;
    let y = 102.0 + (row as f32) * 124.0;
    UiRect::new(x, y, 220.0, 114.0)
}

const BUILDER_TEMPLATES: [(BuilderTemplate, &str); 5] = [
    (BuilderTemplate::RedBlue2v2, "2v2 红蓝"),
    (BuilderTemplate::RedBlue3v3, "3v3 团战"),
    (BuilderTemplate::RedBlue4v4, "4v4 大战"),
    (BuilderTemplate::Challenge1v3, "1v3 挑战"),
    (BuilderTemplate::AllFfa, "全员混战"),
];

fn builder_template_rect(idx: usize) -> UiRect {
    let x = 104.0 + (idx as f32) * 128.0;
    UiRect::new(x, 108.0, 120.0, 26.0)
}

fn builder_seat_card_rect(slot: usize) -> UiRect {
    let col = slot % 2;
    let row = slot / 2;
    let x = 22.0 + (col as f32) * 366.0;
    let y = 142.0 + (row as f32) * 54.0;
    UiRect::new(x, y, 350.0, 46.0)
}

fn builder_seat_control_rect(slot: usize) -> UiRect {
    let card = builder_seat_card_rect(slot);
    UiRect::new(card.x + 42.0, card.y + 7.0, 198.0, 32.0)
}

fn builder_seat_team_rect(slot: usize) -> UiRect {
    let card = builder_seat_card_rect(slot);
    UiRect::new(card.x + 246.0, card.y + 7.0, 96.0, 32.0)
}

fn lobby_seat_card_rect(slot: usize) -> UiRect {
    let col = slot % 2;
    let row = slot / 2;
    let x = 22.0 + (col as f32) * 366.0;
    let y = 208.0 + (row as f32) * 42.0;
    UiRect::new(x, y, 350.0, 36.0)
}

fn lobby_seat_team_rect(slot: usize) -> UiRect {
    let card = lobby_seat_card_rect(slot);
    UiRect::new(card.x + 258.0, card.y + 4.0, 84.0, 28.0)
}

fn settings_cell_rect(col: usize, row: usize) -> UiRect {
    let x = if col == 0 { 22.0 } else { 388.0 };
    let y = 78.0 + (row as f32) * 49.0;
    UiRect::new(x, y, 350.0, 43.0)
}

fn settings_cell_pill_rect(col: usize, row: usize) -> UiRect {
    let c = settings_cell_rect(col, row);
    UiRect::new(c.x + c.w - 170.0, c.y + 6.5, 162.0, 30.0)
}

fn settings_cell_stepper_rects(col: usize, row: usize) -> (UiRect, UiRect) {
    let p = settings_cell_pill_rect(col, row);
    (
        UiRect::new(p.x, p.y, 36.0, p.h),
        UiRect::new(p.x + p.w - 36.0, p.y, 36.0, p.h),
    )
}

fn replay_list_row_rect(row: usize) -> UiRect {
    UiRect::new(22.0, 144.0 + (row as f32) * 47.0, 404.0, 42.0)
}

fn skin_mod_row_rect(row: usize) -> UiRect {
    UiRect::new(448.0, 106.0 + (row as f32) * 46.0, 290.0, 41.0)
}

fn sound_mod_row_rect(row: usize) -> UiRect {
    UiRect::new(448.0, 290.0 + (row as f32) * 46.0, 290.0, 41.0)
}

fn online_sync_btn_css_rect(viewport: Viewport, safe: SafeAreaInsets) -> UiRect {
    let x = (safe.left + 12.0).max(10.0) + 188.0;
    let y = (safe.top + 8.0).max(8.0);
    let _ = viewport;
    UiRect::new(x, y, 88.0, 26.0)
}

fn default_bot_catalog() -> Vec<BotCatalogItem> {
    vec![
        BotCatalogItem {
            kind: 0,
            id: "laika".to_owned(),
            name: "Laika".to_owned(),
            title: "原版 4399 AI".to_owned(),
            available: true,
        },
        BotCatalogItem {
            kind: 1,
            id: "master".to_owned(),
            name: "Master4399".to_owned(),
            title: "全武器大师".to_owned(),
            available: true,
        },
        BotCatalogItem {
            kind: 2,
            id: "sniper".to_owned(),
            name: "Sniper".to_owned(),
            title: "折射狙击手".to_owned(),
            available: true,
        },
        BotCatalogItem {
            kind: 3,
            id: "rusher".to_owned(),
            name: "Rusher".to_owned(),
            title: "狂暴突击手".to_owned(),
            available: true,
        },
        BotCatalogItem {
            kind: 4,
            id: "trapper".to_owned(),
            name: "Trapper".to_owned(),
            title: "诡雷控场师".to_owned(),
            available: true,
        },
    ]
}

fn default_skin_packs() -> Vec<ModPackItem> {
    vec![ModPackItem {
        id: BUILTIN_PACK_ID.to_owned(),
        name: "4399 原版经典".to_owned(),
        author: "Pure 4399".to_owned(),
        base_url: "/assets/skins".to_owned(),
        builtin: true,
    }]
}

fn default_sound_packs() -> Vec<ModPackItem> {
    vec![ModPackItem {
        id: BUILTIN_PACK_ID.to_owned(),
        name: "4399 原版音效".to_owned(),
        author: "Pure 4399".to_owned(),
        base_url: "/assets/sounds".to_owned(),
        builtin: true,
    }]
}

fn default_builder_seats() -> [BuilderSeat; 8] {
    [
        BuilderSeat {
            control: BuilderControl::Human(0),
            team: Some(0),
        },
        BuilderSeat {
            control: BuilderControl::Bot(0),
            team: Some(0),
        },
        BuilderSeat {
            control: BuilderControl::Bot(0),
            team: Some(1),
        },
        BuilderSeat {
            control: BuilderControl::Bot(0),
            team: Some(1),
        },
        BuilderSeat {
            control: BuilderControl::Bot(0),
            team: Some(2),
        },
        BuilderSeat {
            control: BuilderControl::Bot(0),
            team: Some(2),
        },
        BuilderSeat {
            control: BuilderControl::Bot(0),
            team: Some(3),
        },
        BuilderSeat {
            control: BuilderControl::Bot(0),
            team: Some(3),
        },
    ]
}

pub struct ClientApp {
    session: GameSession,
    aux_renderer: SceneRenderer,
    net_client: NetClient,
    online_hud: SpectatorHud,
    online_sound_tracker: SoundTracker,
    online_alpha: f32,
    online_input_accum_ms: f64,
    online_round_start_tick: u64,
    online_recorded_replays: Vec<MemoryReplayEntry>,
    #[cfg(test)]
    replay_payload_reads: std::cell::Cell<usize>,
    last_net_error_shown: String,

    replay_player: Option<ReplayPlayer>,
    replay_title: String,
    replay_prev_snapshot: Option<RenderSnapshot>,
    replay_hud: SpectatorHud,
    replay_feed: crate::seat_feed::ReplayFeed,
    replay_sound_tracker: SoundTracker,
    replay_dragging_timeline: bool,
    replay_touch_scrub_id: Option<i32>,

    touch: TouchController,
    coarse_pointer_device: bool,
    native_landscape_active: bool,
    fullscreen_active: bool,
    pending_display_tap: Option<(i32, UiHit)>,

    host_commands: Vec<HostCommand>,
    portraits: PortraitStore,
    pending_portrait_tap: Option<PortraitKey>,
    /// A finger that went down on a side card (touch path): opens the picker if lifted there.
    pending_portrait_touch: Option<(i32, PortraitKey)>,
    /// A formal spectator may follow one team's chat (`None` = everyone), switched with
    /// `T` or by tapping the corner log, which is drawn at `team_chat_rect`.
    chat_team_filter: Option<u8>,
    team_chat_rect: Option<crate::render::layout::CssRect>,
    sound_cues: Vec<SoundCue>,
    audio_volume: f32,

    menu_open: bool,
    active_tab: MenuTab,
    multi_subtab: MultiSubTab,
    pending_preset: DuelPreset,
    duel_ai_kind: u8,
    pending_mode: tank_core::MatchMode,
    pending_large_maze: bool,

    builder_count: usize,
    builder_seats: [BuilderSeat; 8],

    default_ws_url: String,
    online_ws_url: String,
    online_room_id: String,
    online_player_name: String,
    online_role: SeatRole,
    lobby_add_bot_kind: u8,
    focused_field: Option<u8>,
    ime_composing: bool,

    bot_catalog: Vec<BotCatalogItem>,
    skin_packs: Vec<ModPackItem>,
    sound_packs: Vec<ModPackItem>,
    selected_skin_id: String,
    selected_sound_id: String,
    server_replays: Vec<ServerReplayItem>,
    replay_page: usize,
    skin_page: usize,
    sound_page: usize,

    toast: Option<(String, f64)>,
    clock_ms: f64,
    next_seed: u64,
    pointer_css: (f32, f32),
    pointer_inside: bool,
    mouse_editor_dragging: bool,
    last_viewport: Viewport,
    hovered_hit: Option<UiHit>,
    ui_key_down: [bool; KeyCode::COUNT],
    extra_key_down: u8,
}

impl ClientApp {
    /// 默认启动在主菜单打开状态（`menu_open = true`, `active_tab = MenuTab::Duel`，底层已就绪一局 `VsLaika` 浅色战场作为背景）。
    pub fn new(seed: u64, pack: Option<&RawAssetPack>) -> Self {
        let mut session = GameSession::new(seed, pack);
        session.set_menu_paused(true);
        let aux_renderer = SceneRenderer::new(pack);
        let pending_preset = session.setup().preset;
        let pending_mode = session.battle().next_mode();
        let pending_large_maze = session.setup().large_maze;
        let auto_room_num = (seed % 9000) + 1000;

        Self {
            session,
            aux_renderer,
            net_client: NetClient::new(),
            online_hud: SpectatorHud::new(),
            online_sound_tracker: SoundTracker::new(),
            online_alpha: 1.0,
            online_input_accum_ms: 0.0,
            online_round_start_tick: 0,
            online_recorded_replays: Vec::new(),
            #[cfg(test)]
            replay_payload_reads: Default::default(),
            last_net_error_shown: String::new(),

            replay_player: None,
            replay_title: String::new(),
            replay_prev_snapshot: None,
            replay_hud: SpectatorHud::new(),
            replay_feed: Default::default(),
            replay_sound_tracker: SoundTracker::new(),
            replay_dragging_timeline: false,
            replay_touch_scrub_id: None,

            touch: TouchController::new(TouchConfig::default()),
            coarse_pointer_device: false,
            native_landscape_active: false,
            fullscreen_active: false,
            pending_display_tap: None,

            host_commands: Vec::new(),
            portraits: PortraitStore::new(),
            pending_portrait_tap: None,
            pending_portrait_touch: None,
            chat_team_filter: None,
            team_chat_rect: None,
            sound_cues: Vec::new(),
            audio_volume: 0.80,

            menu_open: true,
            active_tab: MenuTab::Duel,
            multi_subtab: MultiSubTab::FreeBuilder,
            pending_preset,
            duel_ai_kind: 0,
            pending_mode,
            pending_large_maze,

            builder_count: 4,
            builder_seats: default_builder_seats(),

            default_ws_url: DEFAULT_WS_URL.to_owned(),
            online_ws_url: DEFAULT_WS_URL.to_owned(),
            online_room_id: format!("room_{auto_room_num}"),
            online_player_name: "玩家1".to_owned(),
            online_role: SeatRole::Human,
            lobby_add_bot_kind: 0,
            focused_field: None,
            ime_composing: false,

            bot_catalog: default_bot_catalog(),
            skin_packs: default_skin_packs(),
            sound_packs: default_sound_packs(),
            selected_skin_id: BUILTIN_PACK_ID.to_owned(),
            selected_sound_id: BUILTIN_PACK_ID.to_owned(),
            server_replays: Vec::new(),
            replay_page: 0,
            skin_page: 0,
            sound_page: 0,

            toast: None,
            clock_ms: 1000.0,
            next_seed: seed,
            pointer_css: (0.0, 0.0),
            pointer_inside: false,
            mouse_editor_dragging: false,
            last_viewport: Viewport::compute(1280.0, 720.0, 1.0, 1.0),
            hovered_hit: None,
            ui_key_down: [false; KeyCode::COUNT],
            extra_key_down: 0,
        }
    }

    pub fn set_skin_pack(&mut self, pack: Option<&RawAssetPack>) {
        self.session.set_skin_pack(pack);
        self.aux_renderer.set_skin_pack(pack);
    }

    pub fn session(&self) -> &GameSession {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut GameSession {
        &mut self.session
    }

    pub fn menu_open(&self) -> bool {
        self.menu_open
    }

    pub fn set_menu_open(&mut self, open: bool) {
        if !open {
            self.pending_display_tap = None;
            self.focused_field = None;
            self.ime_composing = false;
        } else {
            self.touch.set_editor_open(false);
            self.pending_mode = self.selected_mode();
        }
        self.menu_open = open;
        self.session.set_menu_paused(open);
        if open {
            self.flush_neutral_online_human_input();
        }
        self.refresh_hover();
    }

    pub fn active_tab(&self) -> MenuTab {
        self.active_tab
    }

    pub fn set_active_tab(&mut self, tab: MenuTab) {
        if self.active_tab != tab {
            self.pending_display_tap = None;
            self.focused_field = None;
            self.ime_composing = false;
        }
        self.active_tab = tab;
        self.refresh_hover();
    }

    pub fn active_mode_name(&self) -> &'static str {
        if self.replay_player.is_some() {
            "replay"
        } else {
            match self.net_client.state() {
                NetConnState::InMatch => "online_match",
                NetConnState::Connecting | NetConnState::InLobby => "online_lobby",
                NetConnState::Disconnected => "local",
            }
        }
    }

    pub fn online_state_summary(&self) -> (NetConnState, Option<u8>, bool, usize) {
        let occupied = self.net_client.seats().iter().filter(|s| s.occupied).count();
        (
            self.net_client.state(),
            self.net_client.your_slot(),
            self.net_client.is_host(),
            occupied,
        )
    }

    pub fn replay_tick_summary(&self) -> Option<(u32, u32, bool)> {
        self.replay_player
            .as_ref()
            .map(|rp| (rp.current_tick(), rp.total_ticks(), rp.is_takeover_active()))
    }

    pub fn active_snapshot(&self) -> &RenderSnapshot {
        if let Some(ref rp) = self.replay_player {
            rp.snapshot()
        } else if let Some(snap) = self.net_client.snapshot() {
            snap
        } else {
            self.session.snapshot()
        }
    }

    pub fn open_touch_editor_preview(&mut self) {
        self.set_menu_open(false);
        self.touch.set_pinned_visible(true);
        self.touch.set_editor_open(true);
        self.session.keyboard_mut().reset();
        self.session.mouse_mut().clear_trigger_state();
        self.flush_neutral_online_human_input();
    }

    /// Configures an 8-player multi-faction builder showcase on Tab 2A (used by `render_png --scene multi_8p`).
    pub fn configure_multi_8p_preview(&mut self) {
        self.builder_count = 8;
        self.builder_seats = [
            BuilderSeat {
                control: BuilderControl::Human(0),
                team: Some(0),
            },
            BuilderSeat {
                control: BuilderControl::Bot(1),
                team: Some(0),
            },
            BuilderSeat {
                control: BuilderControl::Human(1),
                team: Some(1),
            },
            BuilderSeat {
                control: BuilderControl::Bot(2),
                team: Some(1),
            },
            BuilderSeat {
                control: BuilderControl::Bot(3),
                team: Some(2),
            },
            BuilderSeat {
                control: BuilderControl::Bot(4),
                team: Some(2),
            },
            BuilderSeat {
                control: BuilderControl::Bot(0),
                team: Some(3),
            },
            BuilderSeat {
                control: BuilderControl::Bot(0),
                team: None,
            },
        ];
        self.multi_subtab = MultiSubTab::FreeBuilder;
        self.set_active_tab(MenuTab::Multi);
        self.set_menu_open(true);
    }

    pub fn drain_host_commands(&mut self) -> Vec<HostCommand> {
        self.pump_session_uploads();
        self.pump_net_client_queues();
        self.pump_portraits();
        std::mem::take(&mut self.host_commands)
    }

    /// Applies portraits the room server sent and asks the shell to decode new bytes.
    fn pump_portraits(&mut self) {
        let mut changed = false;
        for ev in self.net_client.drain_portrait_events() {
            changed |= match ev {
                PortraitEvent::Reset => {
                    self.portraits.clear_online();
                    true
                }
                PortraitEvent::Set { slot, bytes } => {
                    self.portraits.set_bytes(PortraitKey::Online(slot), &bytes)
                }
            };
        }
        for req in self.portraits.take_decode_requests() {
            self.host_commands.push(HostCommand::DecodePortrait {
                key: req.key,
                generation: req.generation,
                bytes: req.bytes,
            });
        }
        if changed {
            self.sync_local_portraits();
        }
    }

    /// Portrait pixel bytes still kept on this side (they are dropped once the painter
    /// holds each texture).
    pub fn portrait_pixels_held(&self) -> usize {
        self.portraits.held_bytes()
    }

    fn sync_local_portraits(&mut self) {
        self.session.set_portraits(self.portraits.local_sprites());
        self.session.set_portrait_files(self.portraits.local_files());
    }

    /// Restores a local seat's saved picture at start-up.
    pub fn load_saved_portrait(&mut self, seat: u8, bytes: &[u8]) {
        let key = PortraitKey::Local(seat);
        if self.portraits.set_bytes(key, bytes) && seat == 0 {
            self.net_client.set_own_portrait(bytes.to_vec());
        }
    }

    /// The shell's answer to [`HostCommand::PickPortrait`]: the file to save and send,
    /// and the same picture as RGBA pixels to draw.
    pub fn portrait_picked(&mut self, key: PortraitKey, bytes: Vec<u8>, width: u32, height: u32, rgba: Vec<u8>) {
        let Some(bitmap) = crate::painter::BitmapRgba::new(width, height, rgba) else {
            self.show_toast("这张图片读不出来，换一张试试");
            return;
        };
        let shared: std::sync::Arc<[u8]> = std::sync::Arc::from(bytes.as_slice());
        if !self.portraits.set_picked(key, bytes, bitmap) {
            self.show_toast("这张图片压缩后仍太大或格式不支持，换一张试试");
            return;
        }
        match key {
            PortraitKey::Local(seat) => {
                self.sync_local_portraits();
                self.host_commands.push(HostCommand::SavePortrait { seat, bytes: shared.clone() });
                if seat == 0 {
                    self.net_client.set_own_portrait(shared.to_vec());
                }
            }
            // The host dressing a server bot: the room sends it back to everyone.
            PortraitKey::Online(slot) => self.net_client.set_seat_portrait(slot, shared.to_vec()),
            PortraitKey::Replay(_) => {}
        }
        self.show_toast(if self.portraits.is_animated(key) { "动态立绘已更新" } else { "立绘已更新" });
    }

    /// The shell's answer to [`HostCommand::DecodePortrait`].
    pub fn portrait_decoded(&mut self, key: PortraitKey, generation: u32, width: u32, height: u32, rgba: Vec<u8>) {
        let Some(bitmap) = crate::painter::BitmapRgba::new(width, height, rgba) else {
            return;
        };
        if self.portraits.decoded(key, generation, bitmap) && matches!(key, PortraitKey::Local(_)) {
            self.sync_local_portraits();
        }
    }

    /// The mouse steers a tank in live play, so a click is a shot wherever it lands.
    fn mouse_aiming_live(&self) -> bool {
        self.session.mouse().mode() != crate::mouse::MouseMode::Off
            && matches!(self.active_snapshot().phase(), RoundPhase::Playing)
    }

    /// Which picture a click at this point would change, if it lands on a side-card
    /// portrait the player may set: any seat of a local game, my own seat online, or,
    /// for the host, a server bot's seat online.
    /// Teams of the online match, for a formal spectator only (players never filter).
    fn spectator_chat_teams(&self) -> Vec<u8> {
        if self.net_client.state() != NetConnState::InMatch || self.net_client.role() != SeatRole::Spectator {
            return Vec::new();
        }
        let Some(battle) = self.net_client.battle() else { return Vec::new() };
        let mut teams: Vec<u8> = (0..battle.tanks().len()).filter_map(|i| battle.team_of(i)).collect();
        teams.sort_unstable();
        teams.dedup();
        if teams.len() < 2 { Vec::new() } else { teams }
    }

    /// The team whose chat the spectator follows now, if that team is still in the match.
    fn active_chat_team_filter(&self) -> Option<u8> {
        self.chat_team_filter.filter(|t| self.spectator_chat_teams().contains(t))
    }

    fn cycle_chat_team_filter(&mut self) -> bool {
        let teams = self.spectator_chat_teams();
        if teams.is_empty() {
            return false;
        }
        self.chat_team_filter = seat_feed::next_team_filter(&teams, self.active_chat_team_filter());
        true
    }

    /// Team messages the online view shows: all that reached this client, or one team's.
    fn online_said(&self) -> Vec<Said<'_>> {
        self.net_client
            .team_messages_for(self.active_chat_team_filter())
            .map(|m| Said { tick: m.tick, slot: m.from, text: m.text.as_str() })
            .collect()
    }

    fn chat_filter_header(&self) -> Option<String> {
        if self.spectator_chat_teams().is_empty() {
            return None;
        }
        Some(match self.active_chat_team_filter() {
            Some(t) => format!("只看第 {} 队 · 按 T 或点这里切换", u16::from(t) + 1),
            None => "全部队聊 · 按 T 或点这里只看一队".to_owned(),
        })
    }

    /// A tap on the spectator's corner log switches whose chat it follows.
    fn tap_team_chat(&mut self, css_x: f32, css_y: f32) -> bool {
        if self.menu_open || !self.team_chat_rect.is_some_and(|r| r.contains(css_x, css_y)) {
            return false;
        }
        self.cycle_chat_team_filter()
    }

    /// The viewport a frame is laid out in: the on-screen touch controls push the side
    /// cards up. Hit tests must use the same one, or a tap lands on the card's old place.
    fn layout_viewport(&self, viewport: Viewport) -> Viewport {
        let mut viewport = viewport;
        if !self.menu_open {
            viewport.touch_controls = self.touch.control_circles(viewport);
        }
        viewport
    }

    pub fn portrait_key_at(&self, css_x: f32, css_y: f32, viewport: Viewport) -> Option<PortraitKey> {
        if self.menu_open || self.replay_player.is_some() {
            return None;
        }
        let online = self.net_client.state() == NetConnState::InMatch;
        let layout = crate::render::layout::side_layout(self.layout_viewport(viewport), self.active_snapshot())?;
        let card = layout.cards.iter().find(|c| c.rect.contains(css_x, css_y))?;
        if card.slot >= PORTRAIT_SEATS {
            return None;
        }
        if online {
            let mine = self.net_client.your_slot().map(usize::from) == Some(card.slot)
                && self.net_client.role() == SeatRole::Human;
            if mine {
                return Some(PortraitKey::Local(0));
            }
            let server_bot = self.net_client.is_host()
                && self.net_client.seats().iter().any(|s| {
                    usize::from(s.slot) == card.slot && s.occupied && s.role == SeatRole::ServerLaika
                });
            server_bot.then_some(PortraitKey::Online(card.slot as u8))
        } else {
            Some(PortraitKey::Local(card.slot as u8))
        }
    }

    pub fn drain_sound_cues(&mut self) -> Vec<SoundCue> {
        let mut out = self.session.drain_sound_cues();
        if !self.sound_cues.is_empty() {
            out.append(&mut self.sound_cues);
        }
        out
    }

    pub fn flush_partial_replay_on_unload(&mut self) -> Option<(String, Vec<u8>)> {
        if self.replay_player.is_some() {
            return None;
        }
        if self.net_client.state() == NetConnState::Disconnected {
            self.session.flush_partial_replay()
        } else {
            self.net_client.flush_partial_replay_for_unload()
        }
    }

    pub fn online_connection_target(&self) -> (&str, &str, tank_net::SeatRole) {
        (
            self.net_client.ws_url(),
            self.net_client.room_id(),
            self.net_client.role(),
        )
    }

    pub fn active_reconnect_session(&self) -> Option<(&str, &str, &str, tank_net::SeatRole, u128)> {
        self.net_client
            .reconnect_token()
            .filter(|&tok| {
                tok != 0
                    && !self.net_client.ws_url().is_empty()
                    && !self.net_client.room_id().is_empty()
            })
            .map(|tok| {
                (
                    self.net_client.ws_url(),
                    self.net_client.room_id(),
                    self.net_client.player_name(),
                    self.net_client.role(),
                    tok,
                )
            })
    }

    pub fn seed_reconnect_token_if_matching(
        &mut self,
        ws_url: &str,
        room_id: &str,
        role: tank_net::SeatRole,
        token: u128,
    ) -> bool {
        let clean_ws = ws_url.trim();
        let clean_room = room_id.trim();
        if token != 0
            && self.net_client.reconnect_token().is_none()
            && !self.net_client.has_auto_plan()
            && !clean_ws.is_empty()
            && !clean_room.is_empty()
            && self.net_client.ws_url() == clean_ws
            && self.net_client.room_id() == clean_room
            && self.net_client.role() == role
        {
            self.net_client.set_reconnect_token(Some(token));
            true
        } else {
            false
        }
    }

    pub fn apply_saved_session_lobby_defaults(
        &mut self,
        ws_url: &str,
        room_id: &str,
        player_name: &str,
    ) {
        let clean_ws = sanitize_single_line(ws_url);
        if !clean_ws.trim().is_empty() {
            self.online_ws_url = truncate_chars(clean_ws.trim(), 128);
        }
        let clean_room = sanitize_single_line(room_id);
        if !clean_room.trim().is_empty() {
            self.online_room_id = truncate_chars(clean_room.trim(), 32);
        }
        let clean_name = sanitize_single_line(player_name);
        if !clean_name.trim().is_empty() {
            self.online_player_name = truncate_chars(clean_name.trim(), 20);
        }
    }

    pub fn has_active_text_field(&self) -> bool {
        self.menu_open
            && self.active_tab == MenuTab::Multi
            && self.multi_subtab == MultiSubTab::OnlineLobby
            && self.focused_field.is_some()
    }

    pub fn ime_focus_spec(&self, viewport: Viewport) -> Option<ImeFocusSpec> {
        if !self.has_active_text_field() {
            return None;
        }
        let field_id = self.focused_field?;
        let (local_rect, value, max_chars) = match field_id {
            FIELD_ID_WS_URL => (LOBBY_FIELD_WS_RECT, self.online_ws_url.clone(), 128),
            FIELD_ID_ROOM_ID => (LOBBY_FIELD_ROOM_RECT, self.online_room_id.clone(), 32),
            FIELD_ID_NICKNAME => (LOBBY_FIELD_NAME_RECT, self.online_player_name.clone(), 20),
            _ => return None,
        };
        let modal = self.modal_geom(viewport);
        let css = modal.local_rect_to_css(local_rect);
        Some(ImeFocusSpec {
            field_id,
            css_x: css.x,
            css_y: css.y,
            css_w: css.w,
            css_h: css.h,
            value,
            max_chars,
        })
    }

    pub fn on_ime_text_changed(&mut self, field_id: u8, new_value: &str, is_composing: bool) {
        self.ime_composing = is_composing;
        let sanitized = sanitize_single_line(new_value);
        match field_id {
            FIELD_ID_WS_URL => self.online_ws_url = truncate_chars(&sanitized, 128),
            FIELD_ID_ROOM_ID => self.online_room_id = truncate_chars(&sanitized, 32),
            FIELD_ID_NICKNAME => self.online_player_name = truncate_chars(&sanitized, 20),
            _ => {}
        }
    }

    pub fn on_ime_commit_or_blur(&mut self, field_id: u8) {
        self.ime_composing = false;
        if self.focused_field == Some(field_id) {
            self.focused_field = None;
        }
        if field_id == FIELD_ID_NICKNAME {
            if self.online_player_name.trim().is_empty() {
                self.online_player_name = "玩家1".to_owned();
            }
            self.emit_save_preferences();
        }
    }

    pub fn set_default_ws_url(&mut self, ws_url: &str) {
        let trimmed = ws_url.trim();
        if trimmed.is_empty() {
            return;
        }
        let clean = truncate_chars(trimmed, 128);
        if self.online_ws_url.is_empty() || self.online_ws_url == self.default_ws_url {
            self.online_ws_url = clean.clone();
        }
        self.default_ws_url = clean;
    }

    pub fn apply_url_online_params(
        &mut self,
        tab_online: bool,
        ws_url: Option<&str>,
        room_id: Option<&str>,
        player_name: Option<&str>,
    ) {
        if let Some(ws) = ws_url.map(str::trim).filter(|s| !s.is_empty()) {
            self.online_ws_url = truncate_chars(ws, 128);
        }
        let has_room = if let Some(room) = room_id.map(str::trim).filter(|s| !s.is_empty()) {
            self.online_room_id = truncate_chars(room, 32);
            true
        } else {
            false
        };
        if let Some(name) = player_name.map(str::trim).filter(|s| !s.is_empty()) {
            self.online_player_name = truncate_chars(name, 20);
        }
        if tab_online || has_room {
            self.active_tab = MenuTab::Multi;
            self.multi_subtab = MultiSubTab::OnlineLobby;
            self.set_menu_open(true);
        }
    }

    pub fn on_ws_open(&mut self) {
        self.net_client.on_ws_open();
        self.pump_net_client_queues();
    }

    pub fn on_ws_binary(&mut self, bytes: &[u8], now_ms: f64) {
        if now_ms.is_finite() && now_ms > 0.0 {
            self.clock_ms = now_ms;
        }
        let prev_state = self.net_client.state();
        match self.net_client.on_ws_binary(bytes, self.clock_ms) {
            Ok(steps) => {
                if prev_state != NetConnState::InMatch
                    && self.net_client.state() == NetConnState::InMatch
                {
                    self.aux_renderer.forget_camera();
                    self.online_hud.clear();
                    self.online_hud.label_mode = self.session.label_mode();
                    self.sound_cues.push(SoundCue::StopAllLoops);
                    self.online_sound_tracker.reset();
                    self.online_input_accum_ms = 0.0;
                    self.session.keyboard_mut().reset();
                    self.session.mouse_mut().clear_trigger_state();
                    if let Some(snap) = self.net_client.snapshot() {
                        self.online_round_start_tick = snap.tick();
                        self.aux_renderer.update_vfx(snap);
                    }
                    self.set_menu_open(false);
                }

                let laika_1v1 = self.net_client.is_laika_1v1();
                for step in steps {
                    if step.curr_snapshot.round_number() != step.prev_snapshot.round_number() {
                        self.online_round_start_tick = step.curr_snapshot.tick();
                    }
                    self.online_hud.observe_tick(
                        Some(&step.prev_snapshot),
                        &step.curr_snapshot,
                        &step.events,
                        self.net_client.seat_names(),
                        laika_1v1,
                    );
                    let maze = self.net_client.battle().map(tank_core::Battle::maze);
                    self.online_sound_tracker.observe_tick(
                        maze,
                        &step.prev_snapshot,
                        &step.curr_snapshot,
                        &step.events,
                        &step.inputs,
                        &mut self.sound_cues,
                    );
                    self.aux_renderer.update_vfx(&step.curr_snapshot);
                    let frozen = step.curr_snapshot.frozen();
                    self.session.keyboard_mut().set_round_frozen(frozen);
                    if frozen {
                        self.session.mouse_mut().clear_trigger_state();
                    }
                }

                if let Some(err) = self.net_client.last_error() {
                    if err != self.last_net_error_shown {
                        let msg = err.to_owned();
                        self.last_net_error_shown.clone_from(&msg);
                        self.show_toast(msg);
                    }
                } else {
                    self.last_net_error_shown.clear();
                }
            }
            Err(err) => {
                self.show_toast(err);
            }
        }
        self.pump_net_client_queues();
    }

    pub fn on_ws_closed(&mut self, reason: &str) {
        let was_active = self.net_client.state() != NetConnState::Disconnected;
        self.net_client.on_ws_closed(reason);
        self.sound_cues.push(SoundCue::StopAllLoops);
        self.online_sound_tracker.reset();
        self.pump_net_client_queues();
        if was_active {
            let trimmed = reason.trim();
            if trimmed.is_empty() {
                self.show_toast("联机连接已断开");
            } else {
                self.show_toast(format!("联机已断开: {trimmed}"));
            }
        }
    }

    pub fn set_bot_catalog_json(&mut self, json: &str) {
        if let Some(parsed) = parse_bots_json(json) {
            self.merge_bot_catalog(parsed);
        }
    }

    pub fn set_mods_catalog_json(&mut self, json: &str) {
        if let Some((skins, sounds, bots)) = parse_mods_json(json) {
            if !skins.is_empty() {
                self.skin_packs = skins;
                self.skin_page = 0;
            }
            if !sounds.is_empty() {
                self.sound_packs = sounds;
                self.sound_page = 0;
            }
            if !bots.is_empty() {
                self.merge_bot_catalog(bots);
            }
        }
    }

    pub fn set_replays_catalog_json(&mut self, json: &str) {
        if let Some(items) = parse_replays_json(json) {
            self.server_replays = items;
            self.clamp_replay_page();
        }
    }

    pub fn load_replay_bytes(&mut self, title: &str, bytes: &[u8]) -> Result<(), String> {
        let player = ReplayPlayer::from_ttrep_bytes(bytes)?;
        if self.net_client.state() != NetConnState::Disconnected {
            self.disconnect_online();
        }
        self.session.flush_for_mode_switch();
        self.pump_session_uploads();

        self.replay_hud.clear();
        self.replay_hud.label_mode = self.session.label_mode();
        self.replay_sound_tracker.reset();
        self.sound_cues.push(SoundCue::StopAllLoops);
        self.replay_dragging_timeline = false;
        self.replay_touch_scrub_id = None;
        self.replay_prev_snapshot = Some(player.snapshot().clone());
        self.aux_renderer.forget_camera();
        self.aux_renderer.update_vfx(player.snapshot());
        self.replay_title = if title.trim().is_empty() {
            "本地回放".to_owned()
        } else {
            truncate_chars(title.trim(), 48)
        };
        // Pictures saved with the replay; the shell decodes them like any other.
        self.portraits.clear_replay();
        for (slot, bytes) in &player.replay().portraits {
            self.portraits.set_bytes(PortraitKey::Replay(*slot), bytes);
        }
        self.replay_player = Some(player);
        self.set_menu_open(false);
        Ok(())
    }

    pub fn show_toast(&mut self, message: impl Into<String>) {
        let msg = message.into();
        let trimmed = msg.trim();
        if !trimmed.is_empty() {
            self.toast = Some((truncate_chars(trimmed, 72), TOAST_DURATION_MS));
        }
    }

    pub fn set_coarse_pointer_device(&mut self, is_coarse: bool) {
        self.coarse_pointer_device = is_coarse;
        if is_coarse {
            self.touch.activate_from_touch();
        }
    }

    pub fn set_safe_area_insets(&mut self, top: f32, right: f32, bottom: f32, left: f32) {
        self.touch
            .set_safe_area(SafeAreaInsets::new(top, right, bottom, left));
    }

    pub fn set_display_host_state(&mut self, native_landscape: bool, fullscreen: bool) {
        self.native_landscape_active = native_landscape;
        self.fullscreen_active = fullscreen;
    }

    pub fn set_force_landscape_active(&mut self, active: bool) {
        self.touch.set_force_landscape_active(active);
    }

    pub fn force_landscape_active(&self) -> bool {
        self.touch.force_landscape_active()
    }

    pub fn on_touch_pointer_down(
        &mut self,
        pointer_id: i32,
        raw_css_x: f32,
        raw_css_y: f32,
        raw_w: f32,
        raw_h: f32,
        viewport: Viewport,
    ) -> bool {
        self.last_viewport = viewport;
        let (css_x, css_y, _, _) = map_client_to_app_css(
            raw_css_x,
            raw_css_y,
            raw_w,
            raw_h,
            self.touch.force_landscape_active(),
        );

        // 1. Visual touch layout editor takes exclusive priority when open.
        if self.touch.editor_open() {
            if let Some(act) =
                self.touch
                    .on_pointer_down(pointer_id, css_x, css_y, true, viewport, self.menu_open)
            {
                self.handle_touch_ui_action(act);
            }
            return true;
        }

        // 2. Modal & Right Rail taps on touchscreen devices.
        if self.menu_open {
            let modal = self.modal_geom(viewport);
            if modal.card_css.contains(css_x, css_y) {
                let (lx, ly) = modal.css_to_local(css_x, css_y);
                let hit = self.hit_test_modal_local(lx, ly);
                self.clear_focus_unless_field_hit(hit);
                if let Some(h) = hit {
                    if matches!(h, UiHit::SettingsLandscape | UiHit::SettingsFullscreen) {
                        // Touch activates the browser on pointerup, not pointerdown.
                        if self.pending_display_tap.is_none() {
                            self.pending_display_tap = Some((pointer_id, h));
                        }
                    } else {
                        self.apply_ui_hit(h);
                    }
                }
                return true;
            }
        }

        let rail = self.rail_geom(viewport);
        if let Some(btn) = rail.hit_test(css_x, css_y) {
            self.apply_ui_hit(UiHit::Rail(btn));
            return true;
        }
        if rail.panel_css.contains(css_x, css_y) {
            return true;
        }

        if self.menu_open {
            self.set_menu_open(false);
            return true;
        }

        // 3. Online snapshot sync pill when desynced.
        if self.net_client.state() == NetConnState::InMatch
            && self.net_client.desync_detected()
            && online_sync_btn_css_rect(viewport, self.touch.safe_area()).contains(css_x, css_y)
        {
            self.apply_ui_hit(UiHit::OnlineSyncSnapshot);
            return true;
        }

        // 4. Replay floating control bottom bar.
        if let Some(ref mut rp) = self.replay_player {
            if let Some(act) = rp.on_bar_pointer_down(css_x, css_y, viewport) {
                match act {
                    ReplayBarAction::ExitReplay => self.exit_replay_mode(),
                    ReplayBarAction::SeekTick(_) => {
                        self.replay_touch_scrub_id = Some(pointer_id);
                        self.sync_replay_after_seek();
                    }
                    ReplayBarAction::StepBack
                    | ReplayBarAction::StepForward
                    | ReplayBarAction::ToggleTakeover => self.sync_replay_after_seek(),
                    ReplayBarAction::TogglePlay
                    | ReplayBarAction::CycleSpeed
                    | ReplayBarAction::CycleSlot => {}
                }
                return true;
            }
        }

        // 4b. The spectator's corner chat log: follow one team or all.
        if self.tap_team_chat(css_x, css_y) {
            return true;
        }

        // 5. A side card, unless the finger is on the fire button or the joystick's own
        //    zone: the floating joystick would otherwise take every touch on the left cards.
        if !self.touch.editor_open() && !self.touch.hits_fixed_control(css_x, css_y, viewport) {
            if let Some(key) = self.portrait_key_at(css_x, css_y, viewport) {
                self.pending_portrait_touch = Some((pointer_id, key));
                return true;
            }
        }

        // 6. Virtual joystick, fire button, and portrait landscape hint capsule.
        if let Some(act) =
            self.touch
                .on_pointer_down(pointer_id, css_x, css_y, true, viewport, self.menu_open)
        {
            self.handle_touch_ui_action(act);
            return true;
        }
        false
    }

    pub fn on_touch_pointer_move(
        &mut self,
        pointer_id: i32,
        raw_css_x: f32,
        raw_css_y: f32,
        raw_w: f32,
        raw_h: f32,
        viewport: Viewport,
    ) -> bool {
        self.last_viewport = viewport;
        let (css_x, css_y, _, _) = map_client_to_app_css(
            raw_css_x,
            raw_css_y,
            raw_w,
            raw_h,
            self.touch.force_landscape_active(),
        );
        if self.replay_touch_scrub_id == Some(pointer_id) {
            let mut scrubbed = false;
            if let Some(ref mut rp) = self.replay_player {
                scrubbed = rp.on_bar_pointer_move(css_x, css_y, true, viewport).is_some();
            }
            if scrubbed {
                self.sync_replay_after_seek();
            }
            return true;
        }
        self.touch
            .on_pointer_move(pointer_id, css_x, css_y, true, viewport)
    }

    /// Commit a display action only on the matching trusted release inside its original button.
    pub fn on_touch_release_at(
        &mut self,
        id: i32,
        raw_x: f32,
        raw_y: f32,
        raw_w: f32,
        raw_h: f32,
        vp: Viewport,
    ) {
        if let Some((owner, hit)) = self.pending_display_tap {
            if owner == id && self.menu_open && self.active_tab == MenuTab::Settings {
                let (x, y, _, _) = map_client_to_app_css(
                    raw_x,
                    raw_y,
                    raw_w,
                    raw_h,
                    self.force_landscape_active(),
                );
                let (lx, ly) = self.modal_geom(vp).css_to_local(x, y);
                if self.hit_test_modal_local(lx, ly) == Some(hit) {
                    self.apply_ui_hit(hit);
                }
            }
        }
        if let Some((owner, key)) = self.pending_portrait_touch {
            if owner == id {
                let (x, y, _, _) = map_client_to_app_css(raw_x, raw_y, raw_w, raw_h, self.force_landscape_active());
                if self.portrait_key_at(x, y, vp) == Some(key) {
                    self.host_commands.push(HostCommand::PickPortrait { key });
                }
            }
        }
        self.on_touch_pointer_up(id, false);
    }

    pub fn on_touch_pointer_up(&mut self, pointer_id: i32, cancelled: bool) {
        if self.pending_portrait_touch.is_some_and(|(id, _)| id == pointer_id) {
            self.pending_portrait_touch = None;
        }
        if self.pending_display_tap.is_some_and(|(id, _)| id == pointer_id) {
            self.pending_display_tap = None;
        }
        if self.replay_touch_scrub_id == Some(pointer_id) {
            self.replay_touch_scrub_id = None;
        }
        if cancelled {
            let _ = self.touch.on_pointer_cancel(pointer_id);
        } else {
            let _ = self.touch.on_pointer_up(pointer_id);
        }
    }

    pub fn export_preferences_json(&self) -> String {
        let mut out = String::with_capacity(640);
        out.push_str("{\"max_bullets\":");
        out.push_str(&self.session.max_bullets().to_string());
        out.push_str(",\"crate_max\":");
        out.push_str(&self.session.crate_max().to_string());
        out.push_str(",\"crate_interval_mult\":");
        out.push_str(&format_clean_f64(self.session.crate_interval_mult()));
        out.push_str(",\"use_smooth_collision\":");
        out.push_str(bool_json(self.session.use_smooth_collision()));
        out.push_str(",\"brawl\":");
        out.push_str(bool_json(self.pending_mode==tank_core::MatchMode::Brawl));
        out.push_str(",\"mode\":");
        out.push_str(&(self.pending_mode as u8).to_string());
        out.push_str(",\"large_maze\":");
        out.push_str(bool_json(self.pending_large_maze));
        out.push_str(",\"mouse_mode\":");
        push_json_str(&mut out, mouse_mode_id(self.session.mouse().mode()));
        out.push_str(",\"pacing\":");
        push_json_str(&mut out, self.session.pacing().as_id());
        out.push_str(",\"label_mode\":");
        push_json_str(&mut out, label_mode_id(self.session.label_mode()));
        out.push_str(",\"audio_muted\":");
        out.push_str(bool_json(self.session.audio_muted()));
        out.push_str(",\"audio_volume\":");
        out.push_str(&self.audio_volume.to_string());
        out.push_str(",\"use_skin\":");
        out.push_str(bool_json(self.session.use_skin()));
        out.push_str(",\"show_probes\":");
        out.push_str(bool_json(self.session.show_probes()));
        out.push_str(",\"touch_pinned\":");
        out.push_str(bool_json(self.touch.pinned_visible()));
        out.push_str(",\"player_name\":");
        push_json_str(&mut out, &self.online_player_name);
        out.push_str(",\"skin_pack_id\":");
        push_json_str(&mut out, &self.selected_skin_id);
        out.push_str(",\"sound_pack_id\":");
        push_json_str(&mut out, &self.selected_sound_id);
        out.push_str(",\"touch\":");
        out.push_str(&self.touch.config().to_json_string());
        out.push('}');
        out
    }

    pub fn apply_preferences_json(&mut self, json: &str) {
        let mut cur = JsonReader::new(json);
        if cur.expect_byte(b'{').is_none() {
            return;
        }
        cur.skip_ws();
        if cur.peek() == Some(b'}') {
            return;
        }

        let mut new_bullets = self.session.max_bullets();
        let mut new_crate_max = self.session.crate_max();
        let mut new_crate_mult = self.session.crate_interval_mult();
        let mut new_smooth = self.session.use_smooth_collision();
        let mut audio_touched = false;

        while let Some(key) = cur.parse_string() {
            if cur.expect_byte(b':').is_none() {
                break;
            }
            match key.as_str() {
                "max_bullets" => {
                    if let Some(v) = cur.parse_f64() {
                        new_bullets = (v.round() as isize).clamp(1, 10) as usize;
                    }
                }
                "crate_max" => {
                    if let Some(v) = cur.parse_f64() {
                        new_crate_max = (v.round() as isize).clamp(0, 6) as usize;
                    }
                }
                "crate_interval_mult" => {
                    if let Some(v) = cur.parse_f64() {
                        if v.is_finite() && v > 0.0 {
                            new_crate_mult = v.clamp(0.05, 2.0);
                        }
                    }
                }
                "use_smooth_collision" => {
                    if let Some(b) = cur.parse_bool() {
                        new_smooth = b;
                    }
                }
                "brawl" => {
                    if let Some(b) = cur.parse_bool() {
                        self.set_pending_brawl(b);
                    }
                }
                "mode" => {
                    if let Some(mode)=cur.parse_f64().and_then(|n|tank_core::MatchMode::decode(n as u8).ok()) {
                        self.pending_mode=mode;
                    }
                }
                "large_maze" => {
                    if let Some(b) = cur.parse_bool() {
                        self.pending_large_maze = b;
                    }
                }
                "mouse_mode" => {
                    if let Some(s) = cur.parse_string() {
                        if let Some(m) = mouse_mode_from_id(&s) {
                            self.session.mouse_mut().set_mode(m);
                        }
                    }
                }
                "pacing" => {
                    if let Some(s) = cur.parse_string() {
                        if let Some(p) = FramePacing::from_id(&s) {
                            self.session.set_pacing(p);
                        }
                    }
                }
                "label_mode" => {
                    if let Some(s) = cur.parse_string() {
                        if let Some(lm) = label_mode_from_id(&s) {
                            self.set_all_label_modes(lm);
                        }
                    }
                }
                "audio_muted" => {
                    if let Some(b) = cur.parse_bool() {
                        self.session.set_audio_muted(b);
                        audio_touched = true;
                    }
                }
                "audio_volume" => {
                    if let Some(v) = cur.parse_f64() {
                        if v.is_finite() {
                            self.audio_volume = (v as f32).clamp(0.0, 1.0);
                            audio_touched = true;
                        }
                    }
                }
                "use_skin" => {
                    if let Some(b) = cur.parse_bool() {
                        self.session.set_use_skin(b);
                    }
                }
                "show_probes" => {
                    if let Some(b) = cur.parse_bool() {
                        self.session.set_show_probes(b);
                    }
                }
                "touch_pinned" => {
                    if let Some(b) = cur.parse_bool() {
                        self.touch.set_pinned_visible(b);
                    }
                }
                "player_name" => {
                    if let Some(s) = cur.parse_string() {
                        let clean = sanitize_single_line(&s);
                        if !clean.trim().is_empty() {
                            self.online_player_name = truncate_chars(clean.trim(), 20);
                        }
                    }
                }
                "skin_pack_id" => {
                    if let Some(s) = cur.parse_string() {
                        if !s.trim().is_empty() {
                            self.selected_skin_id = truncate_chars(s.trim(), 64);
                        }
                    }
                }
                "sound_pack_id" => {
                    if let Some(s) = cur.parse_string() {
                        if !s.trim().is_empty() {
                            self.selected_sound_id = truncate_chars(s.trim(), 64);
                        }
                    }
                }
                "touch" => {
                    if let Some(raw_obj) = cur.read_raw_value() {
                        if let Some(cfg) = TouchConfig::from_json_str(raw_obj) {
                            self.touch.set_config(cfg);
                        }
                    }
                }
                _ => {
                    if cur.skip_value(1).is_none() {
                        break;
                    }
                }
            }
            cur.skip_ws();
            match cur.peek() {
                Some(b',') => {
                    cur.pos += 1;
                }
                Some(b'}') => break,
                _ => break,
            }
        }

        if new_bullets != self.session.max_bullets()
            || new_crate_max != self.session.crate_max()
            || (new_crate_mult - self.session.crate_interval_mult()).abs() > 1e-6
            || new_smooth != self.session.use_smooth_collision()
        {
            let mut updated = self.session.setup().clone();
            updated.max_bullets = new_bullets;
            updated.crate_max = new_crate_max;
            updated.crate_interval_mult = new_crate_mult;
            updated.use_smooth_collision = new_smooth;
            let was_paused = self.session.menu_paused();
            self.session.start_match(updated);
            self.session.set_menu_paused(was_paused);
        }

        if audio_touched {
            self.host_commands.push(HostCommand::SetAudioVolume {
                muted: self.session.audio_muted(),
                volume: self.audio_volume,
            });
        }
    }

    /// 启动待选的 1v1 预设对局（若对手选了高阶/社区 AI 则自动走 `T0.5` `AutoRoomPlan` 联网拉起，否则零延迟本地开战）。
    pub fn start_selected_duel(&mut self) {
        if self.pending_preset == DuelPreset::VsLaika && self.duel_ai_kind != 0 {
            let cfg = RoomConfig {
                max_tanks: 2,
                max_bullets: self.session.max_bullets().clamp(1, 10) as u8,
                use_smooth_collision: self.session.use_smooth_collision(),
                crate_max: self.session.crate_max().min(6) as u8,
                crate_interval_mult: self.session.crate_interval_mult(),
                mode:self.pending_mode,
                spread_spawns:false,
                brawl_mode:false,
                large_maze: self.pending_large_maze,
                team_2v2: false,
            };
            let plan = AutoRoomPlan {
                config: cfg,
                bot_kinds: vec![self.duel_ai_kind],
                target_teams: None,
            };
            self.launch_auto_ai_room(plan);
            return;
        }

        self.exit_replay_if_any();
        if self.net_client.state() != NetConnState::Disconnected {
            self.disconnect_online();
        }

        let seed = self.next_seed;
        self.next_seed = self.next_seed.wrapping_add(SEED_GAMMA);
        let mut setup = MatchSetup::from_preset(
            self.pending_preset,
            false,
            self.pending_large_maze,
            self.session.max_bullets(),
            seed,
        );
        setup.mode=self.pending_mode;
        setup.crate_max = self.session.crate_max();
        setup.crate_interval_mult = self.session.crate_interval_mult();
        setup.use_smooth_collision = self.session.use_smooth_collision();
        self.session.start_match(setup);
        self.pump_session_uploads();
        self.set_menu_open(false);
    }

    pub fn select_duel_preset(&mut self, preset: DuelPreset) {
        self.pending_preset = preset;
    }

    pub fn set_pending_brawl(&mut self, brawl: bool) {
        self.pending_mode=if brawl {tank_core::MatchMode::Brawl} else {tank_core::MatchMode::Classic};
    }

    pub fn set_pending_mode(&mut self,mode:tank_core::MatchMode){
        self.pending_mode=mode;
    }

    pub fn set_pending_large_maze(&mut self, large_maze: bool) {
        self.pending_large_maze = large_maze;
    }

    pub fn on_focus_or_visible(&mut self) {
        self.session.keyboard_mut().ensure_window_active();
    }

    /// 处理 DOM `KeyboardEvent.code`（`down = true/false`）。返回 `true` 表示属于游戏/菜单识别按键（网页壳应 `preventDefault`）。
    pub fn on_key_event(&mut self, dom_code: &str, down: bool) -> bool {
        self.session.keyboard_mut().ensure_window_active();
        // 1. IME Text Input Shielding: never hijack keys while an HTML input overlay is focused!
        if self.has_active_text_field() {
            if self.ime_composing {
                return false;
            }
            if dom_code == "Escape" || dom_code == "Enter" || dom_code == "NumpadEnter" {
                if down {
                    if let Some(fid) = self.focused_field {
                        self.on_ime_commit_or_blur(fid);
                    }
                }
                return true;
            }
            return false;
        }

        // 2. Extra DOM keys outside `KeyCode` (`Backspace`, `KeyZ`, `F11`, `BracketLeft`, `BracketRight`).
        if let Some(bit) = extra_dom_key_bit(dom_code) {
            let was_down = (self.extra_key_down & bit) != 0;
            if down {
                self.extra_key_down |= bit;
                self.touch.on_keyboard_or_mouse_activity();
            } else {
                self.extra_key_down &= !bit;
                return self.replay_player.is_some()
                    || matches!(dom_code, "KeyZ" | "F11");
            }
            let is_press_edge = !was_down;
            match dom_code {
                "KeyZ" => {
                    if is_press_edge {
                        self.cycle_mouse_mode_and_save();
                    }
                    return true;
                }
                "F11" => {
                    if is_press_edge {
                        self.host_commands.push(HostCommand::ToggleFullscreen);
                    }
                    return true;
                }
                "Backspace" => {
                    if !self.menu_open && is_press_edge {
                        let mut exited = false;
                        if let Some(ref mut rp) = self.replay_player {
                            if rp.is_takeover_active() {
                                rp.exit_takeover();
                                exited = true;
                            }
                        }
                        if exited {
                            self.sync_replay_after_seek();
                            return true;
                        }
                    }
                    return self.replay_player.is_some();
                }
                "BracketLeft" => {
                    if !self.menu_open && is_press_edge {
                        if let Some(ref mut rp) = self.replay_player {
                            if !rp.is_takeover_active() {
                                rp.set_speed(rp.speed().speed_down());
                                return true;
                            }
                        }
                    }
                    return false;
                }
                "BracketRight" => {
                    if !self.menu_open && is_press_edge {
                        if let Some(ref mut rp) = self.replay_player {
                            if !rp.is_takeover_active() {
                                rp.set_speed(rp.speed().speed_up());
                                return true;
                            }
                        }
                    }
                    return false;
                }
                _ => {}
            }
        }

        let Some(key) = KeyCode::from_dom_code(dom_code) else {
            return false;
        };
        let idx = key as usize;
        let was_down = self.ui_key_down[idx];
        self.ui_key_down[idx] = down;

        if !down {
            let _ = self.session.keyboard_mut().set_dom_key(dom_code, false);
            return true;
        }

        self.touch.on_keyboard_or_mouse_activity();
        let is_press_edge = !was_down;

        if key == KeyCode::Escape {
            if is_press_edge {
                if self.touch.editor_open() {
                    self.touch.set_editor_open(false);
                    self.emit_save_preferences();
                } else {
                    self.set_menu_open(!self.menu_open);
                }
            }
            return true;
        }

        if self.menu_open {
            match key {
                KeyCode::Enter => {
                    if is_press_edge {
                        match self.active_tab {
                            MenuTab::Duel => self.start_selected_duel(),
                            MenuTab::Multi => match self.multi_subtab {
                                MultiSubTab::FreeBuilder => self.start_free_builder_match(),
                                MultiSubTab::OnlineLobby => self.trigger_online_primary_action(),
                            },
                            MenuTab::Settings | MenuTab::Replay => self.set_menu_open(false),
                        }
                    }
                    return true;
                }
                KeyCode::Digit1 => {
                    if is_press_edge {
                        self.set_active_tab(MenuTab::Duel);
                    }
                    return true;
                }
                KeyCode::Digit2 => {
                    if is_press_edge {
                        self.set_active_tab(MenuTab::Multi);
                    }
                    return true;
                }
                KeyCode::Digit3 => {
                    if is_press_edge {
                        self.set_active_tab(MenuTab::Settings);
                    }
                    return true;
                }
                KeyCode::Digit4 => {
                    if is_press_edge {
                        self.set_active_tab(MenuTab::Replay);
                    }
                    return true;
                }
                _ => {}
            }
        } else {
            // Replay-mode specific controls (`Space`, `←/→`, `↑/↓` previous/next kill, `G` takeover, `Tab` slot cycle)
            if self.replay_player.is_some() {
                match key {
                    KeyCode::KeyG => {
                        if is_press_edge {
                            let mut entered = false;
                            if let Some(ref mut rp) = self.replay_player {
                                if !rp.is_takeover_active() {
                                    let slot = rp.takeover_slot();
                                    entered = rp.enter_takeover(slot);
                                }
                            }
                            if entered {
                                self.session.keyboard_mut().reset();
                                self.session.mouse_mut().clear_trigger_state();
                                self.sync_replay_after_seek();
                            }
                        }
                        return true;
                    }
                    KeyCode::Space => {
                        let takeover = self
                            .replay_player
                            .as_ref()
                            .is_some_and(ReplayPlayer::is_takeover_active);
                        if !takeover {
                            if is_press_edge {
                                if let Some(ref mut rp) = self.replay_player {
                                    rp.toggle_play_pause();
                                }
                            }
                            return true;
                        }
                    }
                    KeyCode::ArrowLeft => {
                        let takeover = self
                            .replay_player
                            .as_ref()
                            .is_some_and(ReplayPlayer::is_takeover_active);
                        if !takeover {
                            if is_press_edge {
                                if let Some(ref mut rp) = self.replay_player {
                                    rp.step_backward_one();
                                }
                                self.sync_replay_after_seek();
                            }
                            return true;
                        }
                    }
                    KeyCode::ArrowRight => {
                        let takeover = self
                            .replay_player
                            .as_ref()
                            .is_some_and(ReplayPlayer::is_takeover_active);
                        if !takeover {
                            if is_press_edge {
                                if let Some(ref mut rp) = self.replay_player {
                                    rp.step_forward_one();
                                }
                                self.sync_replay_after_seek();
                            }
                            return true;
                        }
                    }
                    KeyCode::ArrowUp | KeyCode::ArrowDown => {
                        let takeover = self
                            .replay_player
                            .as_ref()
                            .is_some_and(ReplayPlayer::is_takeover_active);
                        if !takeover {
                            if is_press_edge {
                                let forward = key == KeyCode::ArrowDown;
                                let jumped = self
                                    .replay_player
                                    .as_mut()
                                    .and_then(|rp| rp.jump_to_kill(forward))
                                    .is_some();
                                if jumped {
                                    self.sync_replay_after_seek();
                                }
                            }
                            return true;
                        }
                    }
                    KeyCode::Tab => {
                        if is_press_edge {
                            if let Some(ref mut rp) = self.replay_player {
                                rp.cycle_takeover_slot();
                            }
                        }
                        return true;
                    }
                    _ => {}
                }
            }

            if key == KeyCode::KeyT && !self.spectator_chat_teams().is_empty() {
                if is_press_edge {
                    self.cycle_chat_team_filter();
                }
                return true;
            }
            match key {
                KeyCode::KeyR => {
                    if is_press_edge {
                        self.trigger_restart_round();
                    }
                    return true;
                }
                KeyCode::KeyB => {
                    if is_press_edge {
                        self.trigger_toggle_brawl();
                    }
                    return true;
                }
                KeyCode::KeyV => {
                    if is_press_edge {
                        self.session.toggle_use_skin();
                        self.emit_save_preferences();
                    }
                    return true;
                }
                KeyCode::KeyP | KeyCode::Tab => {
                    if is_press_edge {
                        self.session.toggle_show_probes();
                        self.emit_save_preferences();
                    }
                    return true;
                }
                KeyCode::F4 | KeyCode::KeyF => {
                    if is_press_edge {
                        self.session.cycle_pacing();
                        self.emit_save_preferences();
                    }
                    return true;
                }
                KeyCode::KeyU => {
                    if is_press_edge {
                        self.toggle_audio_mute_and_emit();
                    }
                    return true;
                }
                KeyCode::KeyL | KeyCode::KeyN if !self.local_p3_human_active() => {
                    if is_press_edge {
                        self.cycle_label_mode_and_save();
                    }
                    return true;
                }
                _ => {}
            }
        }

        // Forward movement, fire, and sandbox keys to Keyboard (so held keys while opening/closing
        // menu properly latch into `blocked` and release events cleanly unblock them).
        let _ = self.session.keyboard_mut().set_dom_key(dom_code, true);
        true
    }

    pub fn on_pointer_move(&mut self, x: f32, y: f32, inside: bool, viewport: Viewport) {
        self.touch.on_physical_mouse_activity();
        self.pointer_move_inner(x,y,inside,viewport,true);
    }

    /// Touch fallback may operate UI without moving the desktop cursor or stealing aim.
    pub fn on_touch_ui_move(&mut self, x:f32, y:f32, inside:bool, vp:Viewport) {
        self.pointer_move_inner(x,y,inside,vp,false);
    }

    fn pointer_move_inner(&mut self, css_x:f32, css_y:f32, inside:bool, viewport:Viewport, hardware_mouse:bool) {
        self.last_viewport = viewport;
        self.pointer_css = (css_x, css_y);
        self.pointer_inside = inside;
        if hardware_mouse { self.session.mouse_mut().on_pointer_move(css_x, css_y, inside); }

        if self.touch.editor_open() {
            let _ = self.touch.on_pointer_move(-1, css_x, css_y, false, viewport);
            self.refresh_hover();
            return;
        }

        if hardware_mouse && !self.coarse_pointer_device && inside {
            self.touch.on_keyboard_or_mouse_activity();
        }

        if !self.menu_open && self.replay_player.is_some() {
            let mut scrubbed = false;
            if let Some(ref mut rp) = self.replay_player {
                scrubbed = rp
                    .on_bar_pointer_move(css_x, css_y, self.replay_dragging_timeline, viewport)
                    .is_some();
            }
            if scrubbed {
                self.sync_replay_after_seek();
            }
        }
        self.refresh_hover();
    }

    pub fn on_pointer_down(&mut self, x:f32, y:f32, button:i16, vp:Viewport) {
        self.touch.on_physical_mouse_activity();
        self.pointer_down_inner(x,y,button,vp,true);
    }

    pub fn on_touch_ui_down(&mut self,x:f32,y:f32,vp:Viewport) {
        self.pointer_down_inner(x,y,0,vp,false);
    }

    fn pointer_down_inner(&mut self, css_x:f32, css_y:f32, button:i16, viewport:Viewport, hardware_mouse:bool) {
        self.last_viewport = viewport;
        self.pointer_css = (css_x, css_y);
        self.pointer_inside = true;
        if hardware_mouse { self.session.mouse_mut().on_pointer_move(css_x, css_y, true); }

        if button != 0 {
            self.refresh_hover();
            return;
        }

        // 0. Touch layout editor (supports desktop mouse preview & dragging too).
        if self.touch.editor_open() {
            self.mouse_editor_dragging = true;
            if let Some(act) =
                self.touch
                    .on_pointer_down(-1, css_x, css_y, false, viewport, self.menu_open)
            {
                self.handle_touch_ui_action(act);
            }
            self.refresh_hover();
            return;
        }

        // 1. Floating 4-Tab Modal takes top priority when open.
        if self.menu_open {
            let modal = self.modal_geom(viewport);
            if modal.card_css.contains(css_x, css_y) {
                let (lx, ly) = modal.css_to_local(css_x, css_y);
                let hit = self.hit_test_modal_local(lx, ly);
                self.clear_focus_unless_field_hit(hit);
                if let Some(h) = hit {
                    self.apply_ui_hit(h);
                }
                self.refresh_hover();
                return;
            }
        }

        // 2. Right 9-button quick rail (never leaks clicks to battlefield fire).
        let rail = self.rail_geom(viewport);
        if let Some(btn) = rail.hit_test(css_x, css_y) {
            self.focused_field = None;
            self.ime_composing = false;
            self.apply_ui_hit(UiHit::Rail(btn));
            self.refresh_hover();
            return;
        }
        if rail.panel_css.contains(css_x, css_y) {
            self.refresh_hover();
            return;
        }

        // 3. Clicking the dark veil outside both modal card and right rail closes the modal.
        if self.menu_open {
            self.set_menu_open(false);
            return;
        }

        // 4. Online desync resync button.
        if self.net_client.state() == NetConnState::InMatch
            && self.net_client.desync_detected()
            && online_sync_btn_css_rect(viewport, self.touch.safe_area()).contains(css_x, css_y)
        {
            self.apply_ui_hit(UiHit::OnlineSyncSnapshot);
            self.refresh_hover();
            return;
        }

        // 4b. The spectator's corner chat log: follow one team or all.
        if self.tap_team_chat(css_x, css_y) {
            self.refresh_hover();
            return;
        }

        // 5. A side-card portrait: choose a picture. With mouse aiming during live play
        //    the click stays a shot, since the cursor often sweeps over the columns.
        if !(hardware_mouse && self.mouse_aiming_live()) {
            if let Some(key) = self.portrait_key_at(css_x, css_y, viewport) {
                if hardware_mouse {
                    self.host_commands.push(HostCommand::PickPortrait { key });
                } else {
                    // A touch may only open the file picker when it is lifted.
                    self.pending_portrait_tap = Some(key);
                }
                self.refresh_hover();
                return;
            }
        }

        // 6. Replay floating bottom control bar.
        if self.replay_player.is_some() {
            let mut bar_act = None;
            if let Some(ref mut rp) = self.replay_player {
                bar_act = rp.on_bar_pointer_down(css_x, css_y, viewport);
            }
            if let Some(act) = bar_act {
                match act {
                    ReplayBarAction::ExitReplay => self.exit_replay_mode(),
                    ReplayBarAction::SeekTick(_) => {
                        self.replay_dragging_timeline = true;
                        self.sync_replay_after_seek();
                    }
                    ReplayBarAction::StepBack
                    | ReplayBarAction::StepForward
                    | ReplayBarAction::ToggleTakeover => self.sync_replay_after_seek(),
                    ReplayBarAction::TogglePlay
                    | ReplayBarAction::CycleSpeed
                    | ReplayBarAction::CycleSlot => {}
                }
                self.refresh_hover();
                return;
            }
        }

        // 7. Battlefield mouse fire.
        if hardware_mouse { self.session.mouse_mut().on_mouse_down(css_x, css_y); }
        self.refresh_hover();
    }

    /// The DOM switches buttons on pointermove during a chord. Only reconcile releases;
    /// a press that began outside the canvas must never acquire controls.
    pub fn sync_mouse_buttons(&mut self, buttons: u16) {
        self.session.mouse_mut().sync_primary_buttons(buttons);
    }
    pub fn on_pointer_up(&mut self, button:i16) { self.pointer_up_inner(button,true); }
    pub fn on_touch_ui_up(&mut self) { self.pointer_up_inner(0,false); }
    fn pointer_up_inner(&mut self, button:i16, hardware_mouse:bool) {
        if let Some(key) = self.pending_portrait_tap.take() {
            let (x, y) = self.pointer_css;
            if !hardware_mouse && self.portrait_key_at(x, y, self.last_viewport) == Some(key) {
                self.host_commands.push(HostCommand::PickPortrait { key });
            }
        }
        if button == 0 {
            if self.mouse_editor_dragging {
                self.mouse_editor_dragging = false;
                let _ = self.touch.on_pointer_up(-1);
            }
            self.replay_dragging_timeline = false;
            if hardware_mouse { self.session.mouse_mut().on_mouse_up(); }
        }
    }

    pub fn on_pointer_leave(&mut self) {
        self.pointer_inside = false;
        self.hovered_hit = None;
        self.session.mouse_mut().on_leave();
    }

    pub fn on_blur_or_hidden(&mut self) {
        self.pending_display_tap = None;
        self.pointer_inside = false;
        self.hovered_hit = None;
        self.mouse_editor_dragging = false;
        self.replay_dragging_timeline = false;
        self.replay_touch_scrub_id = None;
        self.ui_key_down.fill(false);
        self.extra_key_down = 0;
        self.touch.on_blur_or_hidden();
        self.session.on_blur_or_hidden();
        self.flush_neutral_online_human_input();
    }

    pub fn desired_cursor(&self) -> PointerCursor {
        if self.pointer_inside && self.hovered_hit.is_some() {
            return PointerCursor::Pointer;
        }
        if self.pointer_inside
            && !self.mouse_aiming_live()
            && self.portrait_key_at(self.pointer_css.0, self.pointer_css.1, self.last_viewport).is_some()
        {
            return PointerCursor::Pointer;
        }
        if self.pointer_inside && !self.menu_open {
            if let Some(ref rp) = self.replay_player {
                if rp.bar_contains(self.pointer_css.0, self.pointer_css.1, self.last_viewport) {
                    return PointerCursor::Pointer;
                }
            }
        }
        let has_human_aim = if let Some(ref rp) = self.replay_player {
            rp.is_takeover_active()
        } else if self.net_client.state() == NetConnState::InMatch {
            self.net_client.your_slot().is_some() && self.net_client.role() == SeatRole::Human
        } else {
            self.session.primary_mouse_human_slot().is_some()
        };
        if self
            .session
            .mouse()
            .should_hide_os_cursor(self.menu_open || self.touch.editor_open(), has_human_aim)
        {
            PointerCursor::Hidden
        } else {
            PointerCursor::Default
        }
    }

    /// 推进当前活跃模式（本地 / 联机 / 回放）并绘制完整浅色 4399 舞台、HUD、击杀播报、触屏摇杆、右侧 9 钮快捷栏与 4-Tab 悬浮主菜单。
    pub fn render_frame(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        dt_ms: Option<f64>,
    ) -> BusyFrameCounts {
        for id in self.portraits.take_released() {
            painter.release_sprite(id);
        }
        let viewport = self.layout_viewport(viewport);
        self.last_viewport = viewport;
        let dt = dt_ms.filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0);
        if dt > 0.0 {
            self.clock_ms += dt;
            self.advance_toast_ms(dt);
        }

        // Step active runtime mode.
        if self.replay_player.is_some() {
            if dt > 0.0 && !self.menu_open {
                self.advance_replay_mode(dt, viewport);
            }
        } else if self.net_client.state() != NetConnState::Disconnected {
            self.advance_online_mode(dt, viewport);
        } else if dt > 0.0 {
            let _ = self
                .session
                .step_frame_ms_with_touch(dt, viewport, Some(&mut self.touch));
        }

        if self.touch.take_haptic_pulse() {
            self.host_commands.push(HostCommand::TriggerHapticMs(12));
        }
        self.pump_session_uploads();
        self.pump_net_client_queues();
        if self.portraits.animate(self.clock_ms) {
            self.sync_local_portraits();
        }
        self.refresh_hover();

        let rail = self.rail_geom(viewport);
        // With player columns the kill feed sits over the maze's top-right corner, so it
        // makes way for tanks there and keeps only the two newest cards on a phone.
        let (feed_right, feed_avoid, feed_max) =
            if crate::render::layout::side_layout(viewport, self.active_snapshot()).is_some() {
                let snapshot = self.active_snapshot();
                let small = seat_feed::maze_css_rect(snapshot, viewport).h < 500.0;
                (
                    crate::render::arena_css_edges(snapshot, viewport).0 + 10.0,
                    seat_feed::live_tank_css(snapshot, viewport),
                    if small { 2 } else { crate::spectator_hud::MAX_KILL_FEED_ENTRIES },
                )
            } else {
                (rail.panel_css.x, Vec::new(), crate::spectator_hud::MAX_KILL_FEED_ENTRIES)
            };
        let counts = if self.replay_player.is_some() {
            self.render_replay_world(painter, viewport)
        } else if self.net_client.state() == NetConnState::InMatch {
            self.render_online_world(painter, viewport)
        } else {
            self.session
                .render_world_with_touch(painter, viewport, Some(&self.touch))
        };

        if !self.menu_open {
            if self.replay_player.is_some() {
                self.replay_hud
                    .draw_kill_feed_over(painter, viewport, feed_right, &feed_avoid, feed_max);
                if let Some(ref rp) = self.replay_player {
                    rp.draw_replay_bar(painter, viewport);
                }
            } else if self.net_client.state() == NetConnState::InMatch {
                self.draw_online_spawn_locator_tags(painter, viewport);
                self.online_hud
                    .draw_kill_feed_over(painter, viewport, feed_right, &feed_avoid, feed_max);
                self.draw_online_top_status_bar(painter, viewport);
            } else {
                self.draw_spawn_locator_tags(painter, viewport);
                self.session
                    .draw_kill_feed(painter, viewport, feed_right, &feed_avoid, feed_max);
                if matches!(
                    self.net_client.state(),
                    NetConnState::Connecting | NetConnState::InLobby
                ) {
                    self.draw_online_top_status_bar(painter, viewport);
                }
            }

            self.touch.draw(painter, viewport, self.menu_open);
            self.draw_right_rail(painter, viewport);
        } else {
            // Dim veil over battlefield, then crisp right rail + centered 760x540 modal card.
            painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));
            painter.fill_rect(
                0.0,
                0.0,
                viewport.css_width,
                viewport.css_height,
                Rgba::rgba(0x0F172A, 108),
            );
            painter.set_transform(Affine2d::IDENTITY);

            self.draw_right_rail(painter, viewport);
            self.draw_modal(painter, viewport);
        }

        self.draw_toast_overlay(painter, viewport);
        painter.set_transform(Affine2d::IDENTITY);
        counts
    }

    // --- Internal Runtime Coordinators ---

    fn rail_geom(&self, viewport: Viewport) -> RailGeometry {
        let user_scale = if self.touch.is_visible() {
            self.touch.rail_scale(viewport)
        } else {
            1.0
        };
        let safe = self.touch.safe_area();
        let mut rail = RailGeometry::compute_ext(viewport, safe, user_scale);
        if !self.menu_open {
            rail.fit_battle(viewport, safe, self.active_snapshot());
        }
        rail
    }

    fn modal_geom(&self, viewport: Viewport) -> ModalGeometry {
        let user_scale = if self.touch.is_visible() {
            self.touch.rail_scale(viewport)
        } else {
            1.0
        };
        ModalGeometry::compute_ext(
            viewport, self.touch.safe_area(), user_scale,
            self.coarse_pointer_device && self.active_tab == MenuTab::Settings,
        )
    }

    fn pump_session_uploads(&mut self) {
        if self.session.take_replay_overflow() { self.show_toast("单机回放动作超过上限：本片段未保存"); }
        for (tag, bytes) in self.session.drain_pending_upload_replays() {
            self.host_commands
                .push(HostCommand::UploadAutoReplay { tag, bytes });
        }
    }

    fn pump_net_client_queues(&mut self) {
        for out in self.net_client.drain_outbound() {
            match out {
                NetOutbound::Connect { ws_url } => {
                    self.host_commands.push(HostCommand::WsConnect { ws_url });
                }
                NetOutbound::SendBinary(data) => {
                    self.host_commands.push(HostCommand::WsSendBinary(data));
                }
                NetOutbound::Disconnect => {
                    self.host_commands.push(HostCommand::WsDisconnect);
                }
            }
        }

        for done in self.net_client.drain_completed_replays() {
            let idx = self.online_recorded_replays.len() + 1;
            let secs = done.replay.total_ticks as f64 / 25.0;
            let title = format!(
                "[联机] #{idx} · {}人 ({secs:.1}s)",
                done.replay.tank_count
            );
            let subtitle = format!("房间 {} · {} 帧 .ttrep v2", self.net_client.room_id(), done.replay.total_ticks);
            let filename = format!("{}.ttrep", sanitize_filename_stem(&done.tag));
            if self.online_recorded_replays.len() >= MAX_ONLINE_MEMORY_REPLAYS {
                self.online_recorded_replays.remove(0);
            }
            let bytes: std::sync::Arc<[u8]> = done.bytes.into();
            self.online_recorded_replays.push(MemoryReplayEntry {
                title,
                subtitle,
                filename,
                bytes: bytes.clone(),
            });
            self.host_commands.push(HostCommand::UploadAutoReplay {
                tag: done.tag,
                bytes,
            });
        }
    }

    fn emit_save_preferences(&mut self) {
        let json = self.export_preferences_json();
        if let Some(HostCommand::SavePreferencesJson(prev)) = self.host_commands.last_mut() {
            *prev = json;
        } else {
            self.host_commands.push(HostCommand::SavePreferencesJson(json));
        }
    }

    fn set_all_label_modes(&mut self, mode: LabelMode) {
        self.session.set_label_mode(mode);
        self.online_hud.label_mode = mode;
        self.replay_hud.label_mode = mode;
    }

    fn cycle_label_mode_and_save(&mut self) {
        let next = self.session.cycle_label_mode();
        self.online_hud.label_mode = next;
        self.replay_hud.label_mode = next;
        self.emit_save_preferences();
    }

    fn cycle_mouse_mode_and_save(&mut self) {
        let _ = self.session.mouse_mut().cycle_mode();
        self.emit_save_preferences();
    }

    fn toggle_audio_mute_and_emit(&mut self) {
        let muted = self.session.toggle_audio_muted();
        self.host_commands.push(HostCommand::SetAudioVolume {
            muted,
            volume: self.audio_volume,
        });
        self.emit_save_preferences();
    }

    fn adjust_audio_volume(&mut self, delta: f32) {
        let pct = ((self.audio_volume * 100.0).round() + delta * 100.0).clamp(0.0, 100.0);
        self.audio_volume = pct / 100.0;
        if self.audio_volume > 0.0 && self.session.audio_muted() {
            self.session.set_audio_muted(false);
        }
        self.host_commands.push(HostCommand::SetAudioVolume {
            muted: self.session.audio_muted(),
            volume: self.audio_volume,
        });
        self.emit_save_preferences();
    }

    fn handle_touch_ui_action(&mut self, act: TouchUiAction) {
        match act {
            TouchUiAction::Consumed => {
                if self.touch.take_haptic_pulse() {
                    self.host_commands.push(HostCommand::TriggerHapticMs(12));
                }
            }
            TouchUiAction::ToggleForceLandscape => {
                let next = !self.touch.force_landscape_active();
                self.touch.set_force_landscape_active(next);
                self.host_commands
                    .push(HostCommand::RequestForceLandscape(next));
            }
            TouchUiAction::EditorSaved => {
                self.emit_save_preferences();
                self.show_toast("触屏键位布局已保存");
            }
        }
    }

    fn local_p3_human_active(&self) -> bool {
        self.replay_player.is_none()
            && self.net_client.state() == NetConnState::Disconnected
            && self.session.setup().slots.contains(&SlotRole::Human(2))
    }

    fn selected_mode(&self) -> tank_core::MatchMode {
        if self.net_client.state()!=NetConnState::Disconnected {
            self.net_client.room_config().mode
        } else { self.session.battle().next_mode() }
    }

    fn trigger_restart_round(&mut self) {
        if self.replay_player.is_some() {
            if let Some(ref mut rp) = self.replay_player {
                rp.seek_to_tick(0);
                rp.set_paused(false);
            }
            self.sync_replay_after_seek();
            if self.menu_open {
                self.set_menu_open(false);
            }
        } else if self.net_client.state() == NetConnState::InMatch {
            if self.net_client.is_host() {
                self.net_client.host_restart_round();
                self.pump_net_client_queues();
                if self.menu_open {
                    self.set_menu_open(false);
                }
            } else {
                self.show_toast("仅联机房主可重开当前回合");
            }
        } else {
            self.session.restart_round();
            self.pump_session_uploads();
            if self.menu_open {
                self.set_menu_open(false);
            }
        }
    }

    fn trigger_toggle_brawl(&mut self) {
        if self.replay_player.is_some() {return;}
        let next=self.selected_mode().next();
        match self.net_client.state() {
            NetConnState::InLobby | NetConnState::InMatch if self.net_client.is_host()=>{
                let mut cfg=self.net_client.room_config();
                cfg.brawl_mode=false;
                cfg.mode=next;
                self.net_client.host_set_config(cfg);
                self.pump_net_client_queues();
            }
            NetConnState::Disconnected=>{
                self.session.queue_mode(next);
                self.pending_mode=next;
                self.emit_save_preferences();
            }
            _=>{self.show_toast("仅房主可选模式");return;}
        }
        if self.net_client.state()!=NetConnState::InLobby {
            self.show_toast(format!("{}：下一局生效",next.label()));
        }
    }

    fn clear_focus_unless_field_hit(&mut self, hit: Option<UiHit>) {
        if !matches!(hit, Some(UiHit::LobbyFocusField(_))) {
            if let Some(fid) = self.focused_field {
                self.on_ime_commit_or_blur(fid);
            }
        }
    }

    fn merge_bot_catalog(&mut self, incoming: Vec<BotCatalogItem>) {
        let mut merged = default_bot_catalog();
        for item in incoming {
            if let Some(existing) = merged.iter_mut().find(|b| b.kind == item.kind) {
                if !item.name.is_empty() {
                    existing.name = item.name;
                }
                if !item.title.is_empty() {
                    existing.title = item.title;
                }
                if !item.id.is_empty() {
                    existing.id = item.id;
                }
                existing.available = item.available;
            } else if item.available {
                merged.push(item);
            }
        }
        merged.sort_by_key(|b| b.kind);
        self.bot_catalog = merged;

        if !self.bot_catalog.iter().any(|b| b.kind == self.duel_ai_kind && b.available) {
            self.duel_ai_kind = 0;
        }
        if !self
            .bot_catalog
            .iter()
            .any(|b| b.kind == self.lobby_add_bot_kind && b.available)
        {
            self.lobby_add_bot_kind = 0;
        }
        for seat in &mut self.builder_seats {
            if let BuilderControl::Bot(k) = seat.control {
                if !self.bot_catalog.iter().any(|b| b.kind == k && b.available) {
                    seat.control = BuilderControl::Bot(0);
                }
            }
        }
    }

    fn next_available_bot_kind(&self, current: u8) -> u8 {
        let avail: Vec<u8> = self
            .bot_catalog
            .iter()
            .filter(|b| b.available)
            .map(|b| b.kind)
            .collect();
        if avail.is_empty() {
            return 0;
        }
        match avail.iter().position(|&k| k == current) {
            Some(pos) => avail[(pos + 1) % avail.len()],
            None => avail[0],
        }
    }

    fn bot_display_name(&self, kind: u8) -> &str {
        self.bot_catalog
            .iter()
            .find(|b| b.kind == kind)
            .map_or("Laika", |b| b.name.as_str())
    }

    fn bot_display_title(&self, kind: u8) -> &str {
        self.bot_catalog
            .iter()
            .find(|b| b.kind == kind)
            .map_or("原版 4399 AI", |b| b.title.as_str())
    }

    fn launch_auto_ai_room(&mut self, plan: AutoRoomPlan) {
        self.exit_replay_if_any();
        self.session.flush_for_mode_switch();
        self.pump_session_uploads();

        let ws = if self.online_ws_url.trim().is_empty() {
            self.default_ws_url.clone()
        } else {
            self.online_ws_url.trim().to_owned()
        };
        let suffix = (self.next_seed % 90_000) + 10_000;
        self.next_seed = self.next_seed.wrapping_add(SEED_GAMMA);
        let auto_room = format!("ai_{suffix}");
        let player_name = if self.online_player_name.trim().is_empty() {
            "玩家1".to_owned()
        } else {
            self.online_player_name.trim().to_owned()
        };

        self.net_client.clear_error();
        self.last_net_error_shown.clear();
        self.net_client
            .connect(&ws, &auto_room, &player_name, SeatRole::Human, Some(plan));
        self.pump_net_client_queues();
        self.show_toast("正在连接服务器创建高阶 AI 对战房...");
    }

    fn apply_builder_template(&mut self, tpl: BuilderTemplate) {
        match tpl {
            BuilderTemplate::RedBlue2v2 => {
                self.builder_count = 4;
                self.builder_seats[0] = BuilderSeat {
                    control: BuilderControl::Human(0),
                    team: Some(0),
                };
                self.builder_seats[1] = BuilderSeat {
                    control: BuilderControl::Bot(0),
                    team: Some(0),
                };
                self.builder_seats[2] = BuilderSeat {
                    control: BuilderControl::Bot(0),
                    team: Some(1),
                };
                self.builder_seats[3] = BuilderSeat {
                    control: BuilderControl::Bot(0),
                    team: Some(1),
                };
            }
            BuilderTemplate::RedBlue3v3 => {
                self.builder_count = 6;
                for i in 0..6 {
                    self.builder_seats[i] = BuilderSeat {
                        control: if i == 0 {
                            BuilderControl::Human(0)
                        } else {
                            BuilderControl::Bot(0)
                        },
                        team: Some(u8::from(i >= 3)),
                    };
                }
            }
            BuilderTemplate::RedBlue4v4 => {
                self.builder_count = 8;
                for i in 0..8 {
                    self.builder_seats[i] = BuilderSeat {
                        control: if i == 0 {
                            BuilderControl::Human(0)
                        } else {
                            BuilderControl::Bot(0)
                        },
                        team: Some(u8::from(i >= 4)),
                    };
                }
            }
            BuilderTemplate::Challenge1v3 => {
                self.builder_count = 4;
                self.builder_seats[0] = BuilderSeat {
                    control: BuilderControl::Human(0),
                    team: Some(0),
                };
                for i in 1..4 {
                    self.builder_seats[i] = BuilderSeat {
                        control: BuilderControl::Bot(0),
                        team: Some(1),
                    };
                }
            }
            BuilderTemplate::AllFfa => {
                for seat in &mut self.builder_seats {
                    seat.team = None;
                }
            }
        }
    }

    fn cycle_builder_seat_control(&mut self, slot: usize) {
        if slot >= 8 {
            return;
        }
        let mut used_humans = [false; 3];
        for (idx, seat) in self.builder_seats.iter().take(self.builder_count).enumerate() {
            if idx != slot {
                if let BuilderControl::Human(h) = seat.control {
                    if usize::from(h) < 3 {
                        used_humans[usize::from(h)] = true;
                    }
                }
            }
        }

        let mut choices: Vec<BuilderControl> = Vec::with_capacity(12);
        for h in 0..3u8 {
            if !used_humans[usize::from(h)] {
                choices.push(BuilderControl::Human(h));
            }
        }
        for b in &self.bot_catalog {
            if b.available {
                choices.push(BuilderControl::Bot(b.kind));
            }
        }
        if choices.is_empty() {
            choices.push(BuilderControl::Bot(0));
        }

        let cur = self.builder_seats[slot].control;
        let next = match choices.iter().position(|&c| c == cur) {
            Some(pos) => choices[(pos + 1) % choices.len()],
            None => choices[0],
        };
        self.builder_seats[slot].control = next;
    }

    fn builder_teams_slice(&self) -> [Option<u8>; 8] {
        std::array::from_fn(|i| self.builder_seats[i].team)
    }

    fn start_free_builder_match(&mut self) {
        let count = self.builder_count.clamp(2, 8);
        let teams_arr = self.builder_teams_slice();
        let teams_vec = teams_arr[..count].to_vec();
        if count_distinct_factions(&teams_vec, count) < 2 {
            self.show_toast("至少需要 2 个不同阵营（或保留独立混战席位）才能开始对局！");
            return;
        }

        let has_elite_bot = self.builder_seats[..count]
            .iter()
            .any(|s| matches!(s.control, BuilderControl::Bot(k) if k != 0));

        if has_elite_bot {
            let human_indices: Vec<usize> = self.builder_seats[..count]
                .iter()
                .enumerate()
                .filter_map(|(i, s)| matches!(s.control, BuilderControl::Human(_)).then_some(i))
                .collect();
            if human_indices.is_empty() {
                self.show_toast("高阶 AI 联机房需保留 1 个 1P 席位作为房主（纯 AI 观战请选原版 Laika）");
                return;
            }
            if human_indices.len() > 1 {
                self.show_toast("高阶 AI 联机房单设备限 1 名真人，请将 2P/3P 改为 AI 或换用 Laika 同屏");
                return;
            }
            let h_idx = human_indices[0];
            let mut bot_kinds = Vec::with_capacity(count - 1);
            let mut occupied_teams = Vec::with_capacity(count);
            occupied_teams.push(self.builder_seats[h_idx].team);
            for (idx, seat) in self.builder_seats[..count].iter().enumerate() {
                if idx == h_idx {
                    continue;
                }
                if let BuilderControl::Bot(k) = seat.control {
                    bot_kinds.push(k);
                    occupied_teams.push(seat.team);
                }
            }
            let any_team = occupied_teams.iter().any(Option::is_some);
            let is_2v2 = count == 4 && occupied_teams.as_slice() == [Some(0), Some(0), Some(1), Some(1)];
            let cfg = RoomConfig {
                max_tanks: count as u8,
                max_bullets: self.session.max_bullets().clamp(1, 10) as u8,
                use_smooth_collision: self.session.use_smooth_collision(),
                crate_max: self.session.crate_max().min(6) as u8,
                crate_interval_mult: self.session.crate_interval_mult(),
                mode:self.pending_mode,
                spread_spawns:count>=4,
                brawl_mode:false,
                large_maze: self.pending_large_maze,
                team_2v2: is_2v2,
            };
            let plan = AutoRoomPlan {
                config: cfg,
                bot_kinds,
                target_teams: any_team.then_some(occupied_teams),
            };
            self.launch_auto_ai_room(plan);
            return;
        }

        // Pure Local 2..=8P Match (Humans + Laika): instant zero-latency start!
        self.exit_replay_if_any();
        if self.net_client.state() != NetConnState::Disconnected {
            self.disconnect_online();
        }

        let seed = self.next_seed;
        self.next_seed = self.next_seed.wrapping_add(SEED_GAMMA);

        let mut slots = Vec::with_capacity(count);
        let mut names = Vec::with_capacity(count);
        let mut laika_ord = 0usize;
        for seat in &self.builder_seats[..count] {
            match seat.control {
                BuilderControl::Human(ord) => {
                    slots.push(SlotRole::Human(ord));
                    names.push(format!("玩家 {}", ord + 1));
                }
                BuilderControl::Bot(_) => {
                    laika_ord += 1;
                    slots.push(SlotRole::Laika);
                    names.push(format!("Laika {laika_ord}"));
                }
            }
        }

        let setup = MatchSetup {
            preset: DuelPreset::VsLaika,
            slots,
            player_names: names,
            teams: teams_vec,
            brawl:false,
            mode:self.pending_mode,
            large_maze: self.pending_large_maze,
            max_bullets: self.session.max_bullets(),
            crate_max: self.session.crate_max(),
            crate_interval_mult: self.session.crate_interval_mult(),
            use_smooth_collision: self.session.use_smooth_collision(),
            seed,
        };
        self.session.start_match(setup);
        self.pump_session_uploads();
        self.set_menu_open(false);
    }

    fn connect_manual_lobby(&mut self) {
        self.exit_replay_if_any();
        self.session.flush_for_mode_switch();
        self.pump_session_uploads();

        let ws = if self.online_ws_url.trim().is_empty() {
            self.default_ws_url.clone()
        } else {
            self.online_ws_url.trim().to_owned()
        };
        let room = if self.online_room_id.trim().is_empty() {
            "room1".to_owned()
        } else {
            self.online_room_id.trim().to_owned()
        };
        let name = if self.online_player_name.trim().is_empty() {
            "玩家1".to_owned()
        } else {
            self.online_player_name.trim().to_owned()
        };
        self.online_ws_url.clone_from(&ws);
        self.online_room_id.clone_from(&room);
        self.online_player_name.clone_from(&name);

        self.net_client.clear_error();
        self.last_net_error_shown.clear();
        self.net_client
            .connect(&ws, &room, &name, self.online_role, None);
        self.pump_net_client_queues();
    }

    fn disconnect_online(&mut self) {
        self.net_client.disconnect();
        self.sound_cues.push(SoundCue::StopAllLoops);
        self.online_sound_tracker.reset();
        self.pump_net_client_queues();
    }

    fn trigger_online_primary_action(&mut self) {
        match self.net_client.state() {
            NetConnState::Disconnected => self.connect_manual_lobby(),
            NetConnState::InLobby => {
                if self.net_client.is_host() {
                    self.request_online_host_start();
                } else {
                    self.toggle_online_ready();
                }
            }
            NetConnState::InMatch => self.set_menu_open(false),
            NetConnState::Connecting => {}
        }
    }

    fn toggle_online_ready(&mut self) {
        if self.net_client.state() != NetConnState::InLobby {
            return;
        }
        let cur_ready = self
            .net_client
            .your_slot()
            .and_then(|s| self.net_client.seats().get(usize::from(s)))
            .is_some_and(|seat| seat.ready);
        self.net_client.set_ready(!cur_ready);
        self.pump_net_client_queues();
    }

    fn cycle_online_lobby_seat_team(&mut self, slot: usize) {
        if self.net_client.state() != NetConnState::InLobby || !self.net_client.is_host() {
            return;
        }
        let seats = self.net_client.seats();
        let Some(target) = seats.get(slot) else {
            return;
        };
        if !target.occupied {
            return;
        }
        let next_team = cycle_opt_team(target.team);
        let occupied_teams: Vec<Option<u8>> = seats
            .iter()
            .filter(|s| s.occupied)
            .map(|s| {
                if usize::from(s.slot) == slot {
                    next_team
                } else {
                    s.team
                }
            })
            .collect();
        if let Err(err) = self.net_client.host_set_teams_for_occupied(&occupied_teams) {
            self.show_toast(err);
        }
        self.pump_net_client_queues();
    }

    fn request_online_host_start(&mut self) {
        if self.net_client.state() != NetConnState::InLobby || !self.net_client.is_host() {
            return;
        }
        let occupied_teams: Vec<Option<u8>> = self
            .net_client
            .seats()
            .iter()
            .filter(|s| s.occupied)
            .map(|s| s.team)
            .collect();
        let has_teams = occupied_teams.iter().any(Option::is_some);
        let expected = has_teams.then_some(occupied_teams.as_slice());
        if let Err(err) = self.net_client.host_request_start_match(expected) {
            self.show_toast(err);
        }
        self.pump_net_client_queues();
    }

    fn copy_online_invite_link(&mut self) {
        let ws = if self.net_client.state() != NetConnState::Disconnected {
            self.net_client.ws_url()
        } else {
            self.online_ws_url.trim()
        };
        let room = if self.net_client.state() != NetConnState::Disconnected {
            self.net_client.room_id()
        } else {
            self.online_room_id.trim()
        };
        let invite = build_invite_url(ws, room);
        self.host_commands.push(HostCommand::CopyText(invite));
        self.show_toast("房间邀请链接已复制到剪贴板");
    }

    fn advance_online_mode(&mut self, dt_ms: f64, viewport: Viewport) {
        self.net_client.tick_ping(self.clock_ms);
        if self.net_client.state() != NetConnState::InMatch {
            return;
        }
        if dt_ms > 0.0 {
            self.online_hud.advance_time_ms(dt_ms);
            self.online_alpha = if self.session.pacing() == FramePacing::Hz25 {
                1.0
            } else {
                self.net_client.advance_interpolation_ms(dt_ms)
            };

            self.online_input_accum_ms =
                (self.online_input_accum_ms + dt_ms).min(ONLINE_INPUT_TICK_MS * 4.0);
            while self.online_input_accum_ms >= ONLINE_INPUT_TICK_MS {
                self.online_input_accum_ms -= ONLINE_INPUT_TICK_MS;
                self.sample_and_send_online_input(viewport);
            }
        }
    }

    fn flush_neutral_online_human_input(&mut self) {
        if self.replay_player.is_none()
            && self.net_client.state() == NetConnState::InMatch
            && self.net_client.role() == SeatRole::Human
        {
            self.net_client.reset_human_input();
            self.online_input_accum_ms = 0.0;
            self.pump_net_client_queues();
        }
    }

    fn focus_ime_field(&mut self, field_id: u8) {
        self.focused_field = Some(field_id);
        self.ime_composing = false;
        self.flush_neutral_online_human_input();
    }

    fn sample_and_send_online_input(&mut self, viewport: Viewport) {
        if self.menu_open
            || self.touch.editor_open()
            || self.has_active_text_field()
            || self.net_client.role() != SeatRole::Human
        {
            return;
        }
        let Some(my_slot_u8) = self.net_client.your_slot() else {
            return;
        };
        let my_slot = usize::from(my_slot_u8);
        let kb = self.session.keyboard_mut().next_tick_3p();
        let kb_merged = or_inputs(kb[0], kb[1]);
        let touch_out = self
            .touch
            .sample_tick(self.net_client.snapshot(), my_slot);
        let mut combined = or_inputs(kb_merged, touch_out.input);
        let mut net_mouse: Option<MouseAimInput> = None;
        if let Some(pt) = touch_out.engine_mouse_aim {
            net_mouse = MouseAimInput::new(1, pt.x, pt.y);
        } else if let Some(pt) = touch_out.engine_remote_aim {
            net_mouse = MouseAimInput::new(2, pt.x, pt.y);
        }

        if self.session.mouse().mode() != MouseMode::Off {
            if let Some(snap_clone) = self.net_client.snapshot().cloned() {
                let camera = self.aux_renderer.input_camera(viewport, &snap_clone);
                let m_out = self.session.mouse_mut().sample_owned_tick(
                    self.touch.desktop_aim_allowed(), my_slot,
                    camera,
                    &snap_clone,
                );
                combined = or_inputs(combined, m_out.input);
                if let Some(pt) = m_out.engine_mouse_aim {
                    net_mouse = MouseAimInput::new(1, pt.x, pt.y);
                } else if let Some(pt) = m_out.engine_remote_aim {
                    net_mouse = MouseAimInput::new(2, pt.x, pt.y);
                }
            }
        }

        self.net_client.send_local_input(combined, net_mouse);
    }

    fn render_online_world(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
    ) -> BusyFrameCounts {
        let Some(raw_frame) = self.net_client.render_frame(self.online_alpha) else {
            return self
                .session
                .render_world_with_touch(painter, viewport, Some(&self.touch));
        };
        let camera = self.aux_renderer.prepare_camera(viewport, raw_frame.snapshot);
        let smooth = self.net_client.room_config().use_smooth_collision;
        let instant_aim = if !self.menu_open && self.net_client.role() == SeatRole::Human {
            self.net_client.your_slot().map(usize::from).and_then(|s| {
                (if self.touch.desktop_aim_allowed() {
                    self.session.mouse().live_classic_aim_deg(s, camera, raw_frame, self.menu_open, smooth)
                } else {
                    self.touch.live_classic_aim_deg(s, raw_frame.snapshot, self.menu_open, smooth)
                })
                    .map(|deg| (s, deg))
            })
        } else {
            None
        };
        let frame = raw_frame.with_instant_aim_opt(instant_aim);
        let seat_names = self.net_client.seat_names();
        let name_refs: Vec<&str> = seat_names.iter().map(String::as_str).collect();
        let max_bullets = usize::from(self.net_client.room_config().max_bullets.clamp(1, 10));
        let laika_1v1 = self.net_client.is_laika_1v1();
        let now_tick = self.net_client.current_tick();
        let said = self.online_said();
        let chat_header = self.chat_filter_header();
        let seat_count = frame.snapshot.tanks().len();
        let display = self.net_client.display();
        let extras = seat_feed::seat_extras(seat_count, display, said.iter().copied(), now_tick, self.net_client.spectator_inputs());
        let chat = seat_feed::recent_chat(said, now_tick);
        for slot in 0..seat_count {
            self.online_hud.set_thought(slot, display.thought(slot, now_tick).map(str::to_owned));
        }
        let opts = RenderOptions {
            player_names: &name_refs,
            show_nameplates: false,
            show_probes: self.session.show_probes(),
            laika_status: None,
            laika_1v1_appearance: laika_1v1,
            use_skin: self.session.use_skin(),
            max_bullets,
            seat_extras: Some(&extras),
            portraits: Some(self.portraits.online_sprites()),
        };
        let counts = self.aux_renderer.render_prepared(painter, camera, frame, &opts);

        let snapshot = frame.snapshot;
        if !matches!(snapshot.phase(), RoundPhase::Reset { .. }) {
            let origin = arena_origin(snapshot);
            let shake_backing = camera.shake;

            self.online_hud.draw_overhead_labels(
                painter,
                viewport,
                shake_backing,
                frame,
                origin,
                seat_names,
                self.net_client.human_slot_mask(),
                max_bullets,
                laika_1v1,
            );
            let drawn = seat_feed::draw_team_chat(painter, viewport, snapshot, &opts, &chat, chat_header.as_deref());
            self.team_chat_rect = drawn.filter(|_| chat_header.is_some());

            if !self.menu_open
                && self.touch.desktop_aim_allowed()
                && self.session.mouse().mode() != MouseMode::Off
                && self.net_client.role() == SeatRole::Human
            {
                if let Some(my_slot) = self.net_client.your_slot().map(usize::from) {
                    let active_skin = self
                        .aux_renderer
                        .skin()
                        .filter(|_| self.session.use_skin());
                    self.session.mouse().draw_reticle(
                        painter,
                        camera,
                        frame,
                        my_slot,
                        laika_1v1,
                        active_skin,
                    );
                }
            }
        }
        counts
    }

    fn advance_replay_mode(&mut self, dt_ms: f64, viewport: Viewport) {
        self.replay_hud.advance_time_ms(dt_ms);
        let controls_blocked =
            self.menu_open || self.touch.editor_open() || self.has_active_text_field();

        let mut prev_snap = self
            .replay_prev_snapshot
            .take()
            .or_else(|| self.replay_player.as_ref().map(|rp| rp.snapshot().clone()));

        let session = &mut self.session;
        let touch = &mut self.touch;
        let committed = if let Some(ref mut rp) = self.replay_player {
            rp.advance_playback_ms(dt_ms, |tk_slot, snap| {
                if controls_blocked {
                    return (tank_core::TankInput::default(), None);
                }
                let kb = session.keyboard_mut().next_tick_3p();
                let kb_merged = or_inputs(kb[0], kb[1]);
                let touch_out = touch.sample_tick(Some(snap), tk_slot);
                let merged = or_inputs(kb_merged, touch_out.input);
                let desktop = session.mouse_mut().sample_owned_tick(
                    touch.desktop_aim_allowed(), tk_slot, self.aux_renderer.input_camera(viewport, snap), snap);
                let combined = or_inputs(merged, desktop.input);
                let aim = if touch.desktop_aim_allowed() { desktop } else { touch_out };
                (combined, Some(MouseTickOutput { input: Default::default(), ..aim }))
            })
        } else {
            Vec::new()
        };

        if let Some(ref rp) = self.replay_player {
            let names = rp.player_names();
            let maze = rp.battle().maze();
            for (curr_snap, events, inputs) in committed {
                if let Some(ref prev) = prev_snap {
                    self.replay_hud
                        .observe_tick(Some(prev), &curr_snap, &events, names, false);
                    self.replay_sound_tracker.observe_tick(
                        Some(maze),
                        prev,
                        &curr_snap,
                        &events,
                        &inputs,
                        &mut self.sound_cues,
                    );
                }
                self.aux_renderer.update_vfx(&curr_snap);
                prev_snap = Some(curr_snap);
            }
            let next_prev = prev_snap.unwrap_or_else(|| rp.snapshot().clone());
            self.replay_prev_snapshot = Some(next_prev);
        }
        if self.replay_player.is_some() {
            self.sync_replay_thoughts();
        }
    }

    fn sync_replay_thoughts(&mut self) {
        if let Some(ref rp) = self.replay_player {
            let count = rp.snapshot().tanks().len();
            if rp.is_takeover_active() {
                for slot in 0..count {
                    let th = rp.takeover_ai_thought(slot).map(str::to_owned);
                    self.replay_hud.set_thought(slot, th);
                }
            } else {
                // Recorded thoughts at the current tick, also right after a backward seek.
                self.replay_feed.sync(rp.replay(), rp.load_id(), rp.current_tick());
                let tick = u64::from(rp.current_tick());
                for slot in 0..count {
                    let th = self.replay_feed.board().thought(slot, tick).map(str::to_owned);
                    self.replay_hud.set_thought(slot, th);
                }
            }
        }
    }

    fn sync_replay_after_seek(&mut self) {
        self.aux_renderer.forget_camera();
        self.sound_cues.push(SoundCue::StopAllLoops);
        self.replay_sound_tracker.reset();
        if let Some(ref mut rp) = self.replay_player {
            let snap = rp.snapshot().clone();
            let warmup = rp.take_seek_warmup();
            if !warmup.is_empty() || rp.current_tick() == 0 {
                let style = self.aux_renderer.vfx().style();
                *self.aux_renderer.vfx_mut() = crate::vfx::Vfx::new();
                self.aux_renderer.vfx_mut().set_style(style);
                for frame in &warmup { self.aux_renderer.update_vfx(frame); }
            }
            if warmup.is_empty() { self.aux_renderer.update_vfx(&snap); }
            self.replay_prev_snapshot = Some(snap);
        }
        self.sync_replay_thoughts();
    }

    fn render_replay_world(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
    ) -> BusyFrameCounts {
        if let Some(rp) = self.replay_player.as_mut() {
            self.replay_feed.sync(rp.replay(), rp.load_id(), rp.current_tick());
            let laika = replay_is_laika_1v1(rp);
            let palette = crate::assets::author_palette(self.replay_feed.board(), rp.snapshot(), laika);
            rp.set_seat_palette(palette);
        }
        let Some(ref rp) = self.replay_player else {
            return self
                .session
                .render_world_with_touch(painter, viewport, Some(&self.touch));
        };
        let raw_frame: RenderFrame<'_> = rp.interpolated_frame();
        let camera = self.aux_renderer.prepare_camera(viewport, raw_frame.snapshot);
        let instant_aim = if !self.menu_open && rp.is_takeover_active() {
            let s = rp.takeover_slot();
            let smooth = rp.replay().use_smooth_collision;
            (if self.touch.desktop_aim_allowed() {
                    self.session.mouse().live_classic_aim_deg(s, camera, raw_frame, self.menu_open, smooth)
                } else {
                    self.touch.live_classic_aim_deg(s, raw_frame.snapshot, self.menu_open, smooth)
                })
                .map(|deg| (s, deg))
        } else {
            None
        };
        let frame: RenderFrame<'_> = raw_frame.with_instant_aim_opt(instant_aim);
        let names = rp.player_names();
        let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let max_bullets = usize::from(rp.replay().max_bullets.clamp(1, 10));
        let replay_laika_1v1 = replay_is_laika_1v1(rp);
        let now_tick = u64::from(rp.current_tick());
        let seat_count = frame.snapshot.tanks().len();
        let keys = rp.recorded_inputs_at_current_tick();
        let extras = seat_feed::seat_extras(seat_count, self.replay_feed.board(), self.replay_feed.said(), now_tick, &keys);
        let chat = seat_feed::recent_chat(self.replay_feed.said(), now_tick);
        let opts = RenderOptions {
            player_names: &name_refs,
            show_nameplates: false,
            show_probes: self.session.show_probes(),
            laika_status: None,
            laika_1v1_appearance: replay_laika_1v1,
            use_skin: self.session.use_skin(),
            max_bullets,
            seat_extras: Some(&extras),
            portraits: Some(self.portraits.replay_sprites()),
        };
        let counts = self.aux_renderer.render_prepared(painter, camera, frame, &opts);

        let snapshot = frame.snapshot;
        if !matches!(snapshot.phase(), RoundPhase::Reset { .. }) {
            let origin = arena_origin(snapshot);
            let shake_backing = camera.shake;
            let human_mask = if rp.is_takeover_active() && rp.takeover_slot() < 16 {
                1u16 << rp.takeover_slot()
            } else {
                0
            };

            self.replay_hud.draw_overhead_labels(
                painter,
                viewport,
                shake_backing,
                frame,
                origin,
                names,
                human_mask,
                max_bullets,
                replay_laika_1v1,
            );
            let _ = seat_feed::draw_team_chat(painter, viewport, snapshot, &opts, &chat, None);

            if !self.menu_open
                && rp.is_takeover_active()
                && self.touch.desktop_aim_allowed()
                && self.session.mouse().mode() != MouseMode::Off
            {
                let active_skin = self
                    .aux_renderer
                    .skin()
                    .filter(|_| self.session.use_skin());
                self.session.mouse().draw_reticle(
                    painter,
                    camera,
                    frame,
                    rp.takeover_slot(),
                    false,
                    active_skin,
                );
            }
        }
        counts
    }

    fn exit_replay_if_any(&mut self) {
        if self.replay_player.take().is_some() {
            self.portraits.clear_replay();
            self.replay_prev_snapshot = None;
            self.replay_dragging_timeline = false;
            self.replay_touch_scrub_id = None;
            self.replay_hud.clear();
            self.replay_sound_tracker.reset();
            self.sound_cues.push(SoundCue::StopAllLoops);
        }
    }

    fn exit_replay_mode(&mut self) {
        self.exit_replay_if_any();
        self.aux_renderer.update_vfx(self.session.snapshot());
        self.set_menu_open(true);
        self.set_active_tab(MenuTab::Replay);
    }

    fn memory_len(&self) -> usize {
        self.online_recorded_replays.len() + self.session.recorded_entries().len()
    }

    fn memory_metadata(&self, index: usize) -> Option<(&str, &str)> {
        let online = self.online_recorded_replays.len();
        if index < online {
            let e = &self.online_recorded_replays[online - 1 - index];
            return Some((&e.title, &e.subtitle));
        }
        let local = self.session.recorded_entries();
        let e = local.get(local.len().checked_sub(index - online + 1)?)?;
        Some((&e.title, &e.subtitle))
    }

    /// Only explicit open/export actions request a body. The menu renderer uses metadata only.
    fn memory_payload(&self, index: usize) -> Option<(String, std::sync::Arc<[u8]>)> {
        #[cfg(test)]
        self.replay_payload_reads.set(self.replay_payload_reads.get() + 1);
        let online = self.online_recorded_replays.len();
        if index < online {
            let e = &self.online_recorded_replays[online - 1 - index];
            return Some((e.filename.clone(), e.bytes.clone()));
        }
        let local = self.session.recorded_entries();
        let e = local.get(local.len().checked_sub(index - online + 1)?)?;
        Some((format!("{}.ttrep", sanitize_filename_stem(&e.tag)), e.bytes.clone()))
    }

    fn total_workshop_replays(&self) -> usize {
        self.online_recorded_replays.len()
            + self.session.recorded_entries().len()
            + self.server_replays.len()
    }

    fn clamp_replay_page(&mut self) {
        let total = self.total_workshop_replays();
        let max_page = total.saturating_sub(1) / REPLAY_ROWS_PER_PAGE;
        if self.replay_page > max_page {
            self.replay_page = max_page;
        }
    }

    fn export_current_or_latest_replay(&mut self) {
        if let Some(ref rp) = self.replay_player {
            let bytes = rp
                .raw_bytes()
                .map(<[u8]>::to_vec)
                .or_else(|| rp.replay().encode().ok());
            if let Some(data) = bytes {
                let stem = sanitize_filename_stem(&self.replay_title);
                let filename = if stem.is_empty() {
                    "tank_replay.ttrep".to_owned()
                } else {
                    format!("{stem}.ttrep")
                };
                self.host_commands
                    .push(HostCommand::DownloadReplay { filename, bytes: data.into() });
                return;
            }
        }
        if let Some((filename, bytes)) = self.memory_payload(0) {
            self.host_commands.push(HostCommand::DownloadReplay {
                filename,
                bytes,
            });
            return;
        }
        self.show_toast("暂无可导出的本会话录像，先打完一局或打开回放吧");
    }

    fn advance_toast_ms(&mut self, dt_ms: f64) {
        if let Some((_, ref mut rem)) = self.toast {
            *rem -= dt_ms;
            if *rem <= 0.0 {
                self.toast = None;
            }
        }
    }

    // --- Hit-Testing & UI Action Dispatch ---

    fn refresh_hover(&mut self) {
        if !self.pointer_inside || self.touch.editor_open() {
            self.hovered_hit = None;
            return;
        }
        let (cx, cy) = self.pointer_css;
        let vp = self.last_viewport;
        if self.menu_open {
            let modal = self.modal_geom(vp);
            if modal.card_css.contains(cx, cy) {
                let (lx, ly) = modal.css_to_local(cx, cy);
                self.hovered_hit = self.hit_test_modal_local(lx, ly);
                return;
            }
        }
        let rail = self.rail_geom(vp);
        if let Some(btn) = rail.hit_test(cx, cy) {
            self.hovered_hit = Some(UiHit::Rail(btn));
            return;
        }
        if !self.menu_open
            && self.net_client.state() == NetConnState::InMatch
            && self.net_client.desync_detected()
            && online_sync_btn_css_rect(vp, self.touch.safe_area()).contains(cx, cy)
        {
            self.hovered_hit = Some(UiHit::OnlineSyncSnapshot);
            return;
        }
        self.hovered_hit = None;
    }

    fn hit_test_modal_local(&self, lx: f32, ly: f32) -> Option<UiHit> {
        if MODAL_CLOSE_RECT.contains(lx, ly) {
            return Some(UiHit::ModalClose);
        }
        for (idx, &tab) in MenuTab::ALL.iter().enumerate() {
            if modal_tab_rect(idx).contains(lx, ly) {
                return Some(UiHit::ModalTab(tab));
            }
        }
        match self.active_tab {
            MenuTab::Duel => {
                for (idx, &preset) in DuelPreset::ALL.iter().enumerate() {
                    if duel_preset_card_rect(idx).contains(lx, ly) {
                        return Some(UiHit::DuelPresetCard(preset));
                    }
                }
                if DUEL_AI_SELECTOR_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelCycleAiKind);
                }
                if DUEL_RULE_BRAWL_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelToggleBrawl);
                }
                if DUEL_RULE_MAZE_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelToggleLargeMaze);
                }
                if DUEL_RULE_MOUSE_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelCycleMouse);
                }
                if DUEL_START_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelStartMatch);
                }
                if DUEL_RESUME_RECT.contains(lx, ly) {
                    return Some(UiHit::DuelResumeMatch);
                }
                None
            }
            MenuTab::Multi => {
                if MULTI_SUBTAB_BUILDER_RECT.contains(lx, ly) {
                    return Some(UiHit::MultiSwitchSubTab(MultiSubTab::FreeBuilder));
                }
                if MULTI_SUBTAB_ONLINE_RECT.contains(lx, ly) {
                    return Some(UiHit::MultiSwitchSubTab(MultiSubTab::OnlineLobby));
                }
                match self.multi_subtab {
                    MultiSubTab::FreeBuilder => self.hit_test_builder_local(lx, ly),
                    MultiSubTab::OnlineLobby => self.hit_test_lobby_local(lx, ly),
                }
            }
            MenuTab::Settings => self.hit_test_settings_local(lx, ly),
            MenuTab::Replay => self.hit_test_replay_local(lx, ly),
        }
    }

    fn hit_test_builder_local(&self, lx: f32, ly: f32) -> Option<UiHit> {
        if BUILDER_COUNT_DEC_RECT.contains(lx, ly) {
            return Some(UiHit::BuilderCountDec);
        }
        if BUILDER_COUNT_INC_RECT.contains(lx, ly) {
            return Some(UiHit::BuilderCountInc);
        }
        for (idx, &(tpl, _)) in BUILDER_TEMPLATES.iter().enumerate() {
            if builder_template_rect(idx).contains(lx, ly) {
                return Some(UiHit::BuilderApplyTemplate(tpl));
            }
        }
        for slot in 0..8 {
            if slot < self.builder_count {
                if builder_seat_control_rect(slot).contains(lx, ly) {
                    return Some(UiHit::BuilderSeatControl(slot));
                }
                if builder_seat_team_rect(slot).contains(lx, ly) {
                    return Some(UiHit::BuilderSeatTeam(slot));
                }
            } else if builder_seat_card_rect(slot).contains(lx, ly) {
                return Some(UiHit::BuilderActivateSeat(slot));
            }
        }
        if BUILDER_RULE_BRAWL_RECT.contains(lx, ly) {
            return Some(UiHit::BuilderToggleBrawl);
        }
        if BUILDER_RULE_MAZE_RECT.contains(lx, ly) {
            return Some(UiHit::BuilderToggleLargeMaze);
        }
        if BUILDER_START_RECT.contains(lx, ly) {
            return Some(UiHit::BuilderStartMatch);
        }
        if BUILDER_RESUME_RECT.contains(lx, ly) {
            return Some(UiHit::DuelResumeMatch);
        }
        None
    }

    fn hit_test_lobby_local(&self, lx: f32, ly: f32) -> Option<UiHit> {
        if LOBBY_FIELD_WS_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyFocusField(FIELD_ID_WS_URL));
        }
        if LOBBY_FIELD_ROOM_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyFocusField(FIELD_ID_ROOM_ID));
        }
        if LOBBY_FIELD_NAME_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyFocusField(FIELD_ID_NICKNAME));
        }
        if LOBBY_ROLE_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyToggleRole);
        }
        if LOBBY_CONNECT_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyConnectOrDisconnect);
        }
        if LOBBY_INVITE_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyCopyInvite);
        }
        if LOBBY_CAP_DEC_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyHostCapDec);
        }
        if LOBBY_CAP_INC_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyHostCapInc);
        }
        if LOBBY_BOT_KIND_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyCycleAddBotKind);
        }
        if LOBBY_ADD_BOT_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyHostAddBot);
        }
        if LOBBY_REM_BOT_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyHostRemoveBot);
        }
        if self.net_client.state() == NetConnState::InLobby && self.net_client.is_host() {
            for slot in 0..8 {
                if self
                    .net_client
                    .seats()
                    .get(slot)
                    .is_some_and(|s| s.occupied)
                    && lobby_seat_team_rect(slot).contains(lx, ly)
                {
                    return Some(UiHit::LobbySeatTeam(slot));
                }
            }
        }
        if LOBBY_BRAWL_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyHostToggleBrawl);
        }
        if LOBBY_MAZE_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyHostToggleLargeMaze);
        }
        if LOBBY_READY_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyToggleReady);
        }
        if LOBBY_START_RECT.contains(lx, ly) {
            return Some(UiHit::LobbyHostStartMatch);
        }
        if LOBBY_RESUME_RECT.contains(lx, ly) {
            return Some(UiHit::DuelResumeMatch);
        }
        None
    }

    fn hit_test_settings_local(&self, lx: f32, ly: f32) -> Option<UiHit> {
        // Left column (0..7)
        if settings_cell_pill_rect(0, 0).contains(lx, ly) {
            return Some(UiHit::SettingsCycleMouse);
        }
        let (b_dec, b_inc) = settings_cell_stepper_rects(0, 1);
        if b_dec.contains(lx, ly) {
            return Some(UiHit::SettingsBulletsDec);
        }
        if b_inc.contains(lx, ly) {
            return Some(UiHit::SettingsBulletsInc);
        }
        let (c_dec, c_inc) = settings_cell_stepper_rects(0, 2);
        if c_dec.contains(lx, ly) {
            return Some(UiHit::SettingsCrateMaxDec);
        }
        if c_inc.contains(lx, ly) {
            return Some(UiHit::SettingsCrateMaxInc);
        }
        if settings_cell_pill_rect(0, 3).contains(lx, ly) {
            return Some(UiHit::SettingsCycleCrateSpeed);
        }
        if settings_cell_pill_rect(0, 4).contains(lx, ly) {
            return Some(UiHit::SettingsToggleSmoothCollision);
        }
        if settings_cell_pill_rect(0, 5).contains(lx, ly) {
            return Some(UiHit::SettingsCycleTouchMode);
        }
        if settings_cell_pill_rect(0, 6).contains(lx, ly) {
            return Some(UiHit::SettingsToggleFloatingStick);
        }

        // Right column (0..7)
        if settings_cell_pill_rect(1, 0).contains(lx, ly) {
            return Some(UiHit::SettingsCyclePacing);
        }
        if settings_cell_pill_rect(1, 1).contains(lx, ly) {
            return Some(UiHit::SettingsCycleLabelMode);
        }
        if settings_cell_pill_rect(1, 2).contains(lx, ly) {
            return Some(UiHit::SettingsToggleMute);
        }
        let (v_dec, v_inc) = settings_cell_stepper_rects(1, 3);
        if v_dec.contains(lx, ly) {
            return Some(UiHit::SettingsVolumeDec);
        }
        if v_inc.contains(lx, ly) {
            return Some(UiHit::SettingsVolumeInc);
        }
        if settings_cell_pill_rect(1, 4).contains(lx, ly) {
            return Some(UiHit::SettingsToggleSkin);
        }
        if settings_cell_pill_rect(1, 5).contains(lx, ly) {
            return Some(UiHit::SettingsToggleProbes);
        }
        if settings_cell_pill_rect(1, 6).contains(lx, ly) {
            return Some(UiHit::SettingsToggleTouchPinned);
        }

        if self.coarse_pointer_device {
            return MOBILE_SETTINGS_FOOTER.iter()
                .find_map(|&(hit, rect)| rect.contains(lx, ly).then_some(hit));
        }
        if SETTINGS_TOUCH_EDITOR_RECT.contains(lx, ly) {
            return Some(UiHit::SettingsOpenTouchEditor);
        }
        if SETTINGS_RESUME_RECT.contains(lx, ly) {
            return Some(UiHit::DuelResumeMatch);
        }
        None
    }

    fn hit_test_replay_local(&self, lx: f32, ly: f32) -> Option<UiHit> {
        if REPLAY_IMPORT_RECT.contains(lx, ly) {
            return Some(UiHit::ReplayImportLocal);
        }
        if REPLAY_EXPORT_RECT.contains(lx, ly) {
            return Some(UiHit::ReplayExportLatest);
        }
        if REPLAY_REFRESH_RECT.contains(lx, ly) {
            return Some(UiHit::ReplayRefreshCatalogs);
        }
        let total = self.total_workshop_replays();
        let start = self.replay_page * REPLAY_ROWS_PER_PAGE;
        for row in 0..REPLAY_ROWS_PER_PAGE {
            if start + row < total && replay_list_row_rect(row).contains(lx, ly) {
                return Some(UiHit::ReplayPlayRow(row));
            }
        }
        if self.replay_page > 0 && REPLAY_PREV_PAGE_RECT.contains(lx, ly) {
            return Some(UiHit::ReplayPagePrev);
        }
        if start + REPLAY_ROWS_PER_PAGE < total && REPLAY_NEXT_PAGE_RECT.contains(lx, ly) {
            return Some(UiHit::ReplayPageNext);
        }

        if self.skin_packs.len() > MOD_ROWS_PER_SECTION && SKIN_PAGE_RECT.contains(lx, ly) {
            return Some(UiHit::SkinPageCycle);
        }
        let skin_start = self.skin_page * MOD_ROWS_PER_SECTION;
        for row in 0..MOD_ROWS_PER_SECTION {
            if skin_start + row < self.skin_packs.len() && skin_mod_row_rect(row).contains(lx, ly) {
                return Some(UiHit::SkinSelectRow(row));
            }
        }

        if self.sound_packs.len() > MOD_ROWS_PER_SECTION && SOUND_PAGE_RECT.contains(lx, ly) {
            return Some(UiHit::SoundPageCycle);
        }
        let sound_start = self.sound_page * MOD_ROWS_PER_SECTION;
        for row in 0..MOD_ROWS_PER_SECTION {
            if sound_start + row < self.sound_packs.len()
                && sound_mod_row_rect(row).contains(lx, ly)
            {
                return Some(UiHit::SoundSelectRow(row));
            }
        }

        if WORKSHOP_RESUME_RECT.contains(lx, ly) {
            return Some(UiHit::DuelResumeMatch);
        }
        None
    }

    fn apply_ui_hit(&mut self, hit: UiHit) {
        match hit {
            UiHit::Rail(btn) => match btn {
                RailButton::ToggleMenu => self.set_menu_open(!self.menu_open),
                RailButton::PickDuel => {
                    self.set_active_tab(MenuTab::Duel);
                    self.set_menu_open(true);
                }
                RailButton::Restart => self.trigger_restart_round(),
                RailButton::ToggleBrawl => self.trigger_toggle_brawl(),
                RailButton::SpawnCrate => {
                    if self.replay_player.is_none()
                        && self.net_client.state() == NetConnState::Disconnected
                    {
                        let _ = self.session.spawn_debug_crate();
                    }
                }
                RailButton::CycleMouse => self.cycle_mouse_mode_and_save(),
                RailButton::ToggleAudio => self.toggle_audio_mute_and_emit(),
                RailButton::CyclePacing => {
                    let _ = self.session.cycle_pacing();
                    self.emit_save_preferences();
                }
                RailButton::OpenSettings => {
                    self.set_active_tab(MenuTab::Settings);
                    self.set_menu_open(true);
                }
            },
            UiHit::OnlineSyncSnapshot => {
                self.net_client.request_snapshot_sync();
                self.pump_net_client_queues();
                self.show_toast("已请求服务器状态快照同步");
            }
            UiHit::ModalClose | UiHit::DuelResumeMatch => self.set_menu_open(false),
            UiHit::ModalTab(tab) => self.set_active_tab(tab),

            // Tab 1: Duel
            UiHit::DuelPresetCard(preset) => self.select_duel_preset(preset),
            UiHit::DuelCycleAiKind => {
                self.pending_preset = DuelPreset::VsLaika;
                self.duel_ai_kind = self.next_available_bot_kind(self.duel_ai_kind);
            }
            UiHit::DuelToggleBrawl | UiHit::BuilderToggleBrawl => {
                self.pending_mode=self.pending_mode.next();
                self.emit_save_preferences();
            }
            UiHit::BuilderToggleLargeMaze if self.builder_count >= 5 => {
                self.show_toast("5 人及以上固定用大迷宫，4 人及以下可选");
            }
            UiHit::DuelToggleLargeMaze | UiHit::BuilderToggleLargeMaze => {
                self.pending_large_maze = !self.pending_large_maze;
                self.emit_save_preferences();
            }
            UiHit::DuelCycleMouse | UiHit::SettingsCycleMouse => self.cycle_mouse_mode_and_save(),
            UiHit::DuelStartMatch => self.start_selected_duel(),

            // Tab 2: Multi
            UiHit::MultiSwitchSubTab(sub) => {
                if self.multi_subtab != sub {
                    self.focused_field = None;
                    self.ime_composing = false;
                }
                self.multi_subtab = sub;
            }
            UiHit::BuilderCountDec => {
                self.builder_count = self.builder_count.saturating_sub(1).max(2);
            }
            UiHit::BuilderCountInc => {
                self.builder_count = (self.builder_count + 1).min(8);
            }
            UiHit::BuilderApplyTemplate(tpl) => self.apply_builder_template(tpl),
            UiHit::BuilderSeatControl(slot) => self.cycle_builder_seat_control(slot),
            UiHit::BuilderSeatTeam(slot) => {
                if slot < 8 {
                    self.builder_seats[slot].team = cycle_opt_team(self.builder_seats[slot].team);
                }
            }
            UiHit::BuilderActivateSeat(slot) => {
                if slot < 8 && slot >= self.builder_count {
                    self.builder_count = slot + 1;
                }
            }
            UiHit::BuilderStartMatch => self.start_free_builder_match(),

            // Tab 2B: Online Lobby
            UiHit::LobbyFocusField(fid) => {
                if self.net_client.state() == NetConnState::Disconnected {
                    self.focus_ime_field(fid);
                }
            }
            UiHit::LobbyToggleRole => {
                if self.net_client.state() == NetConnState::Disconnected {
                    self.online_role = if self.online_role == SeatRole::Human {
                        SeatRole::Spectator
                    } else {
                        SeatRole::Human
                    };
                }
            }
            UiHit::LobbyConnectOrDisconnect => {
                if self.net_client.state() == NetConnState::Disconnected {
                    self.connect_manual_lobby();
                } else {
                    self.disconnect_online();
                }
            }
            UiHit::LobbyCopyInvite => self.copy_online_invite_link(),
            UiHit::LobbySeatTeam(slot) => self.cycle_online_lobby_seat_team(slot),
            UiHit::LobbyCycleAddBotKind => {
                self.lobby_add_bot_kind = self.next_available_bot_kind(self.lobby_add_bot_kind);
            }
            UiHit::LobbyHostAddBot => {
                if self.net_client.state() == NetConnState::InLobby && self.net_client.is_host() {
                    self.net_client.host_add_bot(self.lobby_add_bot_kind);
                    self.pump_net_client_queues();
                }
            }
            UiHit::LobbyHostRemoveBot => {
                if self.net_client.state() == NetConnState::InLobby && self.net_client.is_host() {
                    self.net_client.host_remove_bot();
                    self.pump_net_client_queues();
                }
            }
            UiHit::LobbyHostCapDec => {
                if self.net_client.state() == NetConnState::InLobby && self.net_client.is_host() {
                    let mut cfg = self.net_client.room_config();
                    cfg.max_tanks = cfg.max_tanks.saturating_sub(1).clamp(2, 8);
                    self.net_client.host_set_config(cfg);
                    self.pump_net_client_queues();
                }
            }
            UiHit::LobbyHostCapInc => {
                if self.net_client.state() == NetConnState::InLobby && self.net_client.is_host() {
                    let mut cfg = self.net_client.room_config();
                    cfg.max_tanks = (cfg.max_tanks + 1).clamp(2, 8);
                    self.net_client.host_set_config(cfg);
                    self.pump_net_client_queues();
                }
            }
            UiHit::LobbyHostToggleBrawl => {
                if self.net_client.state() == NetConnState::InLobby && self.net_client.is_host() {
                    let mut cfg = self.net_client.room_config();
                    cfg.brawl_mode=false;
                    cfg.mode=cfg.mode.next();
                    self.net_client.host_set_config(cfg);
                    self.pump_net_client_queues();
                }
            }
            UiHit::LobbyHostToggleLargeMaze => {
                if self.net_client.state() == NetConnState::InLobby && self.net_client.is_host() {
                    let mut cfg = self.net_client.room_config();
                    cfg.large_maze = !cfg.large_maze;
                    self.net_client.host_set_config(cfg);
                    self.pump_net_client_queues();
                }
            }
            UiHit::LobbyToggleReady => self.toggle_online_ready(),
            UiHit::LobbyHostStartMatch => self.request_online_host_start(),

            // Tab 3: Settings
            UiHit::SettingsBulletsDec => {
                let next = self.session.max_bullets().saturating_sub(1).max(1);
                self.session.set_max_bullets(next);
                self.emit_save_preferences();
            }
            UiHit::SettingsBulletsInc => {
                let next = (self.session.max_bullets() + 1).min(10);
                self.session.set_max_bullets(next);
                self.emit_save_preferences();
            }
            UiHit::SettingsCrateMaxDec => {
                let next = self.session.crate_max().saturating_sub(1);
                self.session.set_crate_max(next);
                self.emit_save_preferences();
            }
            UiHit::SettingsCrateMaxInc => {
                let next = (self.session.crate_max() + 1).min(6);
                self.session.set_crate_max(next);
                self.emit_save_preferences();
            }
            UiHit::SettingsCycleCrateSpeed => {
                let cur = self.session.crate_interval_mult();
                let next = if cur > 1.4 {
                    1.0
                } else if cur > 0.75 {
                    0.5
                } else {
                    2.0
                };
                self.session.set_crate_interval_mult(next);
                self.emit_save_preferences();
            }
            UiHit::SettingsToggleSmoothCollision => {
                let _ = self.session.toggle_use_smooth_collision();
                self.emit_save_preferences();
            }
            UiHit::SettingsCycleTouchMode => {
                let next = self.touch.config().mode.cycle();
                self.touch.config_mut().mode = next;
                self.emit_save_preferences();
            }
            UiHit::SettingsToggleFloatingStick => {
                let cur = self.touch.config().floating_joystick;
                self.touch.config_mut().floating_joystick = !cur;
                self.emit_save_preferences();
            }
            UiHit::SettingsCyclePacing => {
                let _ = self.session.cycle_pacing();
                self.emit_save_preferences();
            }
            UiHit::SettingsCycleLabelMode => self.cycle_label_mode_and_save(),
            UiHit::SettingsToggleMute => self.toggle_audio_mute_and_emit(),
            UiHit::SettingsVolumeDec => self.adjust_audio_volume(-0.10),
            UiHit::SettingsVolumeInc => self.adjust_audio_volume(0.10),
            UiHit::SettingsToggleSkin => {
                let _ = self.session.toggle_use_skin();
                self.emit_save_preferences();
            }
            UiHit::SettingsToggleProbes => {
                let _ = self.session.toggle_show_probes();
                self.emit_save_preferences();
            }
            UiHit::SettingsToggleTouchPinned => {
                let _ = self.touch.toggle_pinned_visible();
                self.emit_save_preferences();
            }
            UiHit::SettingsLandscape => self.host_commands.push(HostCommand::ToggleMobileLandscape),
            UiHit::SettingsFullscreen => self.host_commands.push(HostCommand::ToggleFullscreen),
            UiHit::SettingsOpenTouchEditor => self.open_touch_editor_preview(),

            // Tab 4: Replay & Mods Workshop
            UiHit::ReplayImportLocal => {
                self.host_commands.push(HostCommand::OpenReplayFilePicker);
            }
            UiHit::ReplayExportLatest => self.export_current_or_latest_replay(),
            UiHit::ReplayRefreshCatalogs => {
                self.host_commands.push(HostCommand::RefreshServerCatalogs);
                self.show_toast("正在刷新回放与模组目录...");
            }
            UiHit::ReplayPagePrev => {
                self.replay_page = self.replay_page.saturating_sub(1);
            }
            UiHit::ReplayPageNext => {
                self.replay_page += 1;
                self.clamp_replay_page();
            }
            UiHit::ReplayPlayRow(row) => {
                let idx = self.replay_page * REPLAY_ROWS_PER_PAGE + row;
                let mem_len = self.memory_len();
                if let Some((_, bytes)) = self.memory_payload(idx) {
                    let title = self.memory_metadata(idx).unwrap().0.to_owned();
                    if let Err(err) = self.load_replay_bytes(&title, &bytes) {
                        self.show_toast(err);
                    }
                } else if let Some(srv) = self.server_replays.get(idx - mem_len).cloned() {
                    self.host_commands.push(HostCommand::FetchReplayUrl {
                        url: srv.url,
                        title: srv.title,
                    });
                    self.show_toast("正在拉取回放文件...");
                }
            }
            UiHit::SkinPageCycle => {
                let pages = (self.skin_packs.len() + MOD_ROWS_PER_SECTION - 1)
                    .max(1)
                    / MOD_ROWS_PER_SECTION;
                self.skin_page = (self.skin_page + 1) % pages.max(1);
            }
            UiHit::SkinSelectRow(row) => {
                let idx = self.skin_page * MOD_ROWS_PER_SECTION + row;
                if let Some(pack) = self.skin_packs.get(idx).cloned() {
                    self.selected_skin_id.clone_from(&pack.id);
                    self.host_commands.push(HostCommand::SelectSkinPack {
                        id: pack.id,
                        base_url: pack.base_url,
                    });
                    self.emit_save_preferences();
                }
            }
            UiHit::SoundPageCycle => {
                let pages = (self.sound_packs.len() + MOD_ROWS_PER_SECTION - 1)
                    .max(1)
                    / MOD_ROWS_PER_SECTION;
                self.sound_page = (self.sound_page + 1) % pages.max(1);
            }
            UiHit::SoundSelectRow(row) => {
                let idx = self.sound_page * MOD_ROWS_PER_SECTION + row;
                if let Some(pack) = self.sound_packs.get(idx).cloned() {
                    self.selected_sound_id.clone_from(&pack.id);
                    self.host_commands.push(HostCommand::SelectSoundPack {
                        id: pack.id,
                        base_url: pack.base_url,
                    });
                    self.emit_save_preferences();
                }
            }
        }
    }

    // --- Layer 2: Opening 59-Tick Spawn Locator Tags (only when constant nameplates are Hidden) ---

    fn draw_spawn_locator_tags(&self, painter: &mut dyn Painter, viewport: Viewport) {
        if self.session.show_nameplates() {
            return;
        }
        let opacity = self.session.spawn_tag_opacity();
        if opacity <= 0.005 {
            return;
        }
        let snapshot = self.session.snapshot();
        let setup = self.session.setup();
        let laika = self.session.is_laika_1v1();
        let shake_backing = {
            let stage_xf = viewport.stage_to_backing();
            let origin = arena_origin(snapshot);
            let arena_xf = arena_stage_view(snapshot, origin, viewport);
            self.session
                .renderer()
                .vfx()
                .screen_offset(arena_xf.post_concat(stage_xf).a)
        };
        draw_spawn_locator_pills(
            painter,
            viewport,
            snapshot,
            &setup.player_names,
            Some(&setup.slots),
            laika,
            opacity,
            shake_backing,
        );
    }

    fn draw_online_spawn_locator_tags(&self, painter: &mut dyn Painter, viewport: Viewport) {
        if self.online_hud.label_mode != LabelMode::Hidden {
            return;
        }
        let Some(snapshot) = self.net_client.snapshot() else {
            return;
        };
        let elapsed = snapshot.tick().saturating_sub(self.online_round_start_tick);
        let opacity = if elapsed < 49 {
            1.0
        } else if elapsed < 59 {
            1.0 - (elapsed - 49) as f32 / 10.0
        } else {
            0.0
        };
        if opacity <= 0.005 {
            return;
        }
        let stage_xf = viewport.stage_to_backing();
        let origin = arena_origin(snapshot);
        let arena_xf = arena_stage_view(snapshot, origin, viewport);
        let shake_backing = self
            .aux_renderer
            .vfx()
            .screen_offset(arena_xf.post_concat(stage_xf).a);
        draw_spawn_locator_pills(
            painter,
            viewport,
            snapshot,
            self.net_client.seat_names(),
            None,
            self.net_client.is_laika_1v1(),
            opacity,
            shake_backing,
        );
    }

    fn draw_online_top_status_bar(&self, painter: &mut dyn Painter, viewport: Viewport) {
        painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));
        let safe = self.touch.safe_area();
        let x = (safe.left + 12.0).max(10.0);
        let y = (safe.top + 8.0).max(8.0);
        let h = 26.0_f32;
        let w = 180.0_f32;

        let rtt_str = match self.net_client.rtt_ms() {
            Some(ms) => format!("{ms}ms"),
            None => "--".to_owned(),
        };
        let state_tag = match self.net_client.state() {
            NetConnState::Connecting => "连接中...".to_owned(),
            NetConnState::InLobby => format!("大厅 {} · {rtt_str}", self.net_client.room_id()),
            NetConnState::InMatch => format!("房间 {} · {rtt_str}", self.net_client.room_id()),
            NetConnState::Disconnected => "未连接".to_owned(),
        };

        painter.fill_rounded_rect(x, y + 1.5, w, h, 7.0, Rgba::rgba(0x0F172A, 24));
        painter.fill_rounded_rect(x, y, w, h, 7.0, Rgba::rgba(COL_CARD_BG, 240));
        painter.stroke_rounded_rect(
            x,
            y,
            w,
            h,
            7.0,
            Rgba::rgb(COL_BORDER),
            StrokeStyle::solid(1.0),
        );
        painter.fill_circle(
            x + 11.0,
            y + h * 0.5,
            3.5,
            Rgba::rgb(if self.net_client.desync_detected() {
                COL_RED_4399
            } else {
                COL_GREEN_OK
            }),
        );
        draw_fitted_text(
            painter,
            &state_tag,
            x + 20.0,
            y + h * 0.5,
            w - 28.0,
            TextStyle {
                size_px: 11.4,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        if self.net_client.state() == NetConnState::InMatch && self.net_client.desync_detected() {
            let btn = online_sync_btn_css_rect(viewport, safe);
            let hov = self.hovered_hit == Some(UiHit::OnlineSyncSnapshot);
            painter.fill_rounded_rect(
                btn.x,
                btn.y,
                btn.w,
                btn.h,
                7.0,
                Rgba::rgb(if hov { 0xFFE4E6 } else { COL_RED_TINT }),
            );
            painter.stroke_rounded_rect(
                btn.x,
                btn.y,
                btn.w,
                btn.h,
                7.0,
                Rgba::rgb(COL_RED_4399),
                StrokeStyle::solid(1.3),
            );
            let (bcx, bcy) = btn.center();
            draw_fitted_text(
                painter,
                "⚠ 同步快照",
                bcx,
                bcy,
                btn.w - 10.0,
                TextStyle {
                    size_px: 11.2,
                    weight_bold: true,
                    color: Rgba::rgb(COL_RED_4399),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        painter.set_transform(Affine2d::IDENTITY);
    }

    fn draw_toast_overlay(&self, painter: &mut dyn Painter, viewport: Viewport) {
        let Some((ref text, rem_ms)) = self.toast else {
            return;
        };
        let fade = (rem_ms / 400.0).clamp(0.0, 1.0) as f32;
        if fade <= 0.01 {
            return;
        }

        painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));
        let font_px = 12.6_f32;
        let tw = painter.measure_text(text, font_px, true);
        let w = (tw + 32.0).clamp(160.0, (viewport.css_width - 32.0).max(160.0));
        let h = 32.0_f32;
        let x = 0.5 * (viewport.css_width - w);
        let y = (self.touch.safe_area().top + 10.0).max(10.0);

        painter.fill_rounded_rect(
            x,
            y + 2.0,
            w,
            h,
            8.0,
            Rgba::rgba(0x0F172A, 42).scale_alpha(fade),
        );
        painter.fill_rounded_rect(
            x,
            y,
            w,
            h,
            8.0,
            Rgba::rgba(COL_INK_DARK, 242).scale_alpha(fade),
        );
        painter.stroke_rounded_rect(
            x,
            y,
            w,
            h,
            8.0,
            Rgba::rgba(COL_RED_4399, 220).scale_alpha(fade),
            StrokeStyle::solid(1.2),
        );
        draw_fitted_text(
            painter,
            text,
            x + w * 0.5,
            y + h * 0.5,
            w - 20.0,
            TextStyle {
                size_px: font_px,
                weight_bold: true,
                color: Rgba::WHITE.scale_alpha(fade),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
        painter.set_transform(Affine2d::IDENTITY);
    }

    // --- Layer 4: Right Light-4399 9-Button Quick Rail ---

    fn draw_right_rail(&self, painter: &mut dyn Painter, viewport: Viewport) {
        let rail = self.rail_geom(viewport);
        let s = rail.scale;
        painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));

        painter.fill_rounded_rect(
            rail.panel_css.x,
            rail.panel_css.y + 2.0 * s,
            rail.panel_css.w,
            rail.panel_css.h,
            10.0 * s,
            Rgba::rgba(0x0F172A, 24),
        );
        painter.fill_rounded_rect(
            rail.panel_css.x,
            rail.panel_css.y,
            rail.panel_css.w,
            rail.panel_css.h,
            10.0 * s,
            Rgba::rgba(COL_SUB_BG, 238),
        );
        painter.stroke_rounded_rect(
            rail.panel_css.x,
            rail.panel_css.y,
            rail.panel_css.w,
            rail.panel_css.h,
            10.0 * s,
            Rgba::rgb(COL_BORDER),
            StrokeStyle::solid((1.1 * s).max(0.9)),
        );

        if rail.compact {
            let (x, y) = rail.panel_css.center();
            draw_fitted_text(painter, "菜单/快捷", x, y, rail.panel_css.w - 6.0,
                TextStyle { size_px: (12.2 * s).max(9.0), weight_bold: true,
                            color: Rgba::rgb(COL_TEXT_MAIN), align: TextAlign::Center,
                            baseline: TextBaseline::Middle });
            painter.set_transform(Affine2d::IDENTITY);
            return;
        }
        for &(btn, rect) in &rail.buttons_css {
            let hovered = self.hovered_hit == Some(UiHit::Rail(btn));
            let (label, bg_rgb, fg_rgb, border_opt) = self.rail_button_visual(btn, hovered);
            let r = 6.5 * s;

            painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, r, Rgba::rgb(bg_rgb));
            if let Some(border_rgb) = border_opt {
                painter.stroke_rounded_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    r,
                    Rgba::rgb(border_rgb),
                    StrokeStyle::solid((1.1 * s).max(0.85)),
                );
            }
            let (cx, cy) = rect.center();
            draw_fitted_text(
                painter,
                &label,
                cx,
                cy,
                rect.w - 10.0 * s,
                TextStyle {
                    size_px: 12.2 * s,
                    weight_bold: true,
                    color: Rgba::rgb(fg_rgb),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        painter.set_transform(Affine2d::IDENTITY);
    }

    fn rail_button_visual(
        &self,
        btn: RailButton,
        hovered: bool,
    ) -> (Cow<'static, str>, u32, u32, Option<u32>) {
        let white_btn = |text: Cow<'static, str>| {
            let bg = if hovered { COL_HEADER_BG } else { COL_CARD_BG };
            let border = if hovered { 0x94A3B8 } else { COL_BORDER };
            (text, bg, COL_TEXT_MAIN, Some(border))
        };

        match btn {
            RailButton::ToggleMenu => {
                if self.menu_open {
                    let bg = if hovered { COL_INK_HOVER } else { COL_INK_DARK };
                    (Cow::Borrowed("关闭"), bg, COL_CARD_BG, None)
                } else {
                    let bg = if hovered { COL_RED_HOVER } else { COL_RED_4399 };
                    (Cow::Borrowed("菜单"), bg, COL_CARD_BG, None)
                }
            }
            RailButton::PickDuel => {
                if self.menu_open && self.active_tab == MenuTab::Duel {
                    (
                        Cow::Borrowed("1v1选敌"),
                        COL_RED_TINT,
                        COL_RED_4399,
                        Some(COL_RED_4399),
                    )
                } else {
                    white_btn(Cow::Borrowed("1v1选敌"))
                }
            }
            RailButton::Restart => {
                let bg = if hovered {
                    COL_BLUE_HOVER
                } else {
                    COL_BLUE_ACTION
                };
                (Cow::Borrowed("重开 (R)"), bg, COL_CARD_BG, None)
            }
            RailButton::ToggleBrawl => {
                let next=self.selected_mode();
                let current=self.net_client.battle().unwrap_or_else(||self.session.battle()).mode();
                let title=if current==next {Cow::Borrowed(current.label())} else {Cow::Owned(format!("下局:{}",next.label()))};
                if next!=tank_core::MatchMode::Classic {
                    (title,if hovered {COL_ORANGE_HOVER} else {COL_ORANGE_BRAWL},COL_CARD_BG,None)
                } else {white_btn(title)}
            }
            RailButton::SpawnCrate => white_btn(Cow::Borrowed("刷箱 (C)")),
            RailButton::CycleMouse => {
                let mode = self.session.mouse().mode();
                let label = Cow::Borrowed(mode.short_label());
                match mode {
                    MouseMode::Off => white_btn(label),
                    MouseMode::Classic => (
                        label,
                        if hovered { 0xFFE4E6 } else { COL_RED_TINT },
                        COL_RED_4399,
                        Some(COL_RED_4399),
                    ),
                    MouseMode::New => (
                        label,
                        if hovered { 0xDBEAFE } else { COL_BLUE_TINT },
                        COL_BLUE_HOVER,
                        Some(COL_BLUE_ACTION),
                    ),
                }
            }
            RailButton::ToggleAudio => {
                if self.session.audio_muted() {
                    (
                        Cow::Borrowed("音效:静音"),
                        if hovered { 0xE2E8F0 } else { COL_HEADER_BG },
                        COL_TEXT_SUB,
                        Some(COL_BORDER),
                    )
                } else {
                    white_btn(Cow::Borrowed("音效:开"))
                }
            }
            RailButton::CyclePacing => {
                let raw = self.session.pacing().short_label();
                let text = if raw.contains(':') {
                    Cow::Borrowed(raw)
                } else {
                    Cow::Owned(format!("帧率:{raw}"))
                };
                white_btn(text)
            }
            RailButton::OpenSettings => {
                if self.menu_open && self.active_tab == MenuTab::Settings {
                    (
                        Cow::Borrowed("设置"),
                        COL_RED_TINT,
                        COL_RED_4399,
                        Some(COL_RED_4399),
                    )
                } else {
                    white_btn(Cow::Borrowed("设置"))
                }
            }
        }
    }

    // --- Layer 5: Centered 760x540 Light-4399 4-Tab Floating Modal ---

    fn draw_modal(&self, painter: &mut dyn Painter, viewport: Viewport) {
        let modal = self.modal_geom(viewport);
        painter.set_transform(modal.local_to_backing(viewport.dpr));

        painter.fill_rounded_rect(
            0.0,
            7.0,
            MODAL_LOGICAL_W,
            MODAL_LOGICAL_H,
            14.0,
            Rgba::rgba(0x0F172A, 56),
        );
        painter.fill_rounded_rect(
            0.0,
            0.0,
            MODAL_LOGICAL_W,
            MODAL_LOGICAL_H,
            14.0,
            Rgba::rgb(COL_CARD_BG),
        );

        painter.save();
        painter.clip_rect(0.0, 0.0, MODAL_LOGICAL_W, 62.0);
        painter.fill_rounded_rect(
            0.0,
            0.0,
            MODAL_LOGICAL_W,
            80.0,
            14.0,
            Rgba::rgb(COL_HEADER_BG),
        );
        painter.restore();
        painter.stroke_line(
            0.0,
            62.0,
            MODAL_LOGICAL_W,
            62.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.0),
        );
        painter.stroke_rounded_rect(
            0.0,
            0.0,
            MODAL_LOGICAL_W,
            MODAL_LOGICAL_H,
            14.0,
            Rgba::rgb(COL_BORDER),
            StrokeStyle::solid(1.5),
        );

        // Top Bar Left: "4399" Red Badge + Brand Title
        painter.fill_rounded_rect(16.0, 16.0, 48.0, 30.0, 7.0, Rgba::rgb(COL_RED_4399));
        draw_fitted_text(
            painter,
            "4399",
            40.0,
            31.0,
            42.0,
            TextStyle {
                size_px: 14.5,
                weight_bold: true,
                color: Rgba::WHITE,
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
        draw_fitted_text(
            painter,
            "坦克动荡 · 纯 Rust 网页版",
            72.0,
            31.0,
            170.0,
            TextStyle {
                size_px: 13.8,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        // Top Bar Middle: 4 Tab Capsules
        for (idx, &tab) in MenuTab::ALL.iter().enumerate() {
            let rect = modal_tab_rect(idx);
            let active = self.active_tab == tab;
            let hovered = self.hovered_hit == Some(UiHit::ModalTab(tab));
            let (bg, fg, border_opt) = if active {
                (COL_INK_DARK, COL_CARD_BG, None)
            } else if hovered {
                (0xE8EEF5, COL_TEXT_MAIN, Some(0x94A3B8))
            } else {
                (COL_CARD_BG, COL_TEXT_SUB, Some(COL_BORDER))
            };
            painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 8.0, Rgba::rgb(bg));
            if let Some(b_col) = border_opt {
                painter.stroke_rounded_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    8.0,
                    Rgba::rgb(b_col),
                    StrokeStyle::solid(1.0),
                );
            } else {
                painter.fill_rounded_rect(
                    rect.x + 18.0,
                    rect.y + rect.h - 3.5,
                    rect.w - 36.0,
                    2.5,
                    1.2,
                    Rgba::rgb(COL_RED_4399),
                );
            }
            let (cx, cy) = rect.center();
            draw_fitted_text(
                painter,
                tab.label(),
                cx,
                cy,
                rect.w - 12.0,
                TextStyle {
                    size_px: 13.0,
                    weight_bold: true,
                    color: Rgba::rgb(fg),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        // Top Bar Right: "× 关闭" Button
        let close_hovered = self.hovered_hit == Some(UiHit::ModalClose);
        let close_bg = if close_hovered { COL_RED_TINT } else { COL_CARD_BG };
        let close_fg = if close_hovered { COL_RED_4399 } else { COL_TEXT_MAIN };
        let close_border = if close_hovered { COL_RED_4399 } else { COL_BORDER };
        painter.fill_rounded_rect(
            MODAL_CLOSE_RECT.x,
            MODAL_CLOSE_RECT.y,
            MODAL_CLOSE_RECT.w,
            MODAL_CLOSE_RECT.h,
            8.0,
            Rgba::rgb(close_bg),
        );
        painter.stroke_rounded_rect(
            MODAL_CLOSE_RECT.x,
            MODAL_CLOSE_RECT.y,
            MODAL_CLOSE_RECT.w,
            MODAL_CLOSE_RECT.h,
            8.0,
            Rgba::rgb(close_border),
            StrokeStyle::solid(1.1),
        );
        let (ccx, ccy) = MODAL_CLOSE_RECT.center();
        draw_fitted_text(
            painter,
            "× 关闭",
            ccx,
            ccy,
            MODAL_CLOSE_RECT.w - 10.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(close_fg),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        match self.active_tab {
            MenuTab::Duel => self.draw_tab_duel(painter),
            MenuTab::Multi => self.draw_tab_multi(painter),
            MenuTab::Settings => self.draw_tab_settings(painter),
            MenuTab::Replay => self.draw_tab_replay(painter),
        }

        if self.active_tab == MenuTab::Settings && self.coarse_pointer_device {
            painter.set_transform(Affine2d::IDENTITY);
            return;
        }
        // Unified Footer Shortcut Strip (NO trail key anywhere!)
        painter.stroke_line(
            22.0,
            496.0,
            MODAL_LOGICAL_W - 22.0,
            496.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.0),
        );
        draw_fitted_text(
            painter,
            "快捷键: 1~4 页签 · R 重开 · Z 鼠标模式 · L 名牌三态 · U 静音 · V 贴图/矢量 · P 探针 · F4 帧率 · G 回放接管",
            MODAL_LOGICAL_W * 0.5,
            517.0,
            MODAL_LOGICAL_W - 44.0,
            TextStyle {
                size_px: 11.4,
                weight_bold: false,
                color: Rgba::rgb(COL_TEXT_MUTED),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        painter.set_transform(Affine2d::IDENTITY);
    }

    // --- Tab 1: 原版 1v1 + AI 对手选择 ---

    fn draw_tab_duel(&self, painter: &mut dyn Painter) {
        draw_fitted_text(
            painter,
            "选择原版单机 / 同屏对战模式",
            24.0,
            82.0,
            440.0,
            TextStyle {
                size_px: 13.5,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        draw_fitted_text(
            painter,
            "操作指南与对手 AI 切换",
            492.0,
            82.0,
            240.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_SUB),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        let ai_name = self.bot_display_name(self.duel_ai_kind);
        for (idx, &preset) in DuelPreset::ALL.iter().enumerate() {
            let rect = duel_preset_card_rect(idx);
            let selected = self.pending_preset == preset;
            let hovered = self.hovered_hit == Some(UiHit::DuelPresetCard(preset));

            let bg = if selected {
                COL_RED_TINT
            } else if hovered {
                COL_SUB_BG
            } else {
                COL_CARD_BG
            };
            let border = if selected {
                COL_RED_4399
            } else if hovered {
                0x94A3B8
            } else {
                COL_BORDER
            };
            let bw = if selected { 2.0 } else { 1.2 };

            painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 10.0, Rgba::rgb(bg));
            painter.stroke_rounded_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                10.0,
                Rgba::rgb(border),
                StrokeStyle::solid(bw),
            );
            if selected {
                painter.fill_rounded_rect(
                    rect.x + 1.0,
                    rect.y + 10.0,
                    4.0,
                    rect.h - 20.0,
                    2.0,
                    Rgba::rgb(COL_RED_4399),
                );
            }

            let badge_text = preset.badge();
            let badge_w = (painter.measure_text(badge_text, 10.8, true) + 14.0).clamp(52.0, 124.0);
            let (badge_bg, badge_fg) = if selected {
                (COL_RED_4399, COL_CARD_BG)
            } else {
                (COL_HEADER_BG, COL_TEXT_SUB)
            };
            painter.fill_rounded_rect(
                rect.x + 14.0,
                rect.y + 12.0,
                badge_w,
                20.0,
                5.0,
                Rgba::rgb(badge_bg),
            );
            draw_fitted_text(
                painter,
                badge_text,
                rect.x + 14.0 + badge_w * 0.5,
                rect.y + 22.0,
                badge_w - 8.0,
                TextStyle {
                    size_px: 10.8,
                    weight_bold: true,
                    color: Rgba::rgb(badge_fg),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );

            let card_title: Cow<'_, str> = if preset == DuelPreset::VsLaika {
                Cow::Owned(format!("单机挑战 {ai_name}"))
            } else {
                Cow::Borrowed(preset.title())
            };
            draw_fitted_text(
                painter,
                &card_title,
                rect.x + 14.0,
                rect.y + 52.0,
                rect.w - 26.0,
                TextStyle {
                    size_px: 15.2,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_MAIN),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
            draw_fitted_text(
                painter,
                preset.subtitle(),
                rect.x + 14.0,
                rect.y + 76.0,
                rect.w - 26.0,
                TextStyle {
                    size_px: 12.0,
                    weight_bold: false,
                    color: Rgba::rgb(COL_TEXT_SUB),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );

            let status_note = if selected {
                if preset == DuelPreset::VsLaika && self.duel_ai_kind != 0 {
                    "● 已选高阶 AI (Enter 自动建房)"
                } else {
                    "● 已选模式 (按 Enter 开战)"
                }
            } else {
                "点击选择此模式"
            };
            draw_fitted_text(
                painter,
                status_note,
                rect.x + 14.0,
                rect.y + 98.0,
                rect.w - 26.0,
                TextStyle {
                    size_px: 11.0,
                    weight_bold: selected,
                    color: Rgba::rgb(if selected { COL_RED_4399 } else { COL_TEXT_MUTED }),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        // Right Controls Guide Card
        painter.fill_rounded_rect(490.0, 102.0, 248.0, 160.0, 10.0, Rgba::rgb(COL_SUB_BG));
        painter.stroke_rounded_rect(
            490.0,
            102.0,
            248.0,
            160.0,
            10.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.2),
        );
        draw_fitted_text(
            painter,
            "键鼠 / 触屏操控与沙盒试枪",
            504.0,
            122.0,
            220.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        let guide_lines = [
            "1P: WASD+空格/Q (单人兼容方向键+M)",
            "2P: 方向键 + M   |   3P: IJKL + O",
            "鼠标 (Z): 4399 经典 360° 瞬转直行",
            "手机/平板: 左摇杆 + 右独立连发开火",
            "沙盒试枪: 1-8 切枪 · 9 蛮牛 · 0 护盾",
        ];
        for (i, line) in guide_lines.iter().enumerate() {
            draw_fitted_text(
                painter,
                line,
                504.0,
                147.0 + (i as f32) * 22.5,
                222.0,
                TextStyle {
                    size_px: 11.3,
                    weight_bold: false,
                    color: Rgba::rgb(COL_TEXT_SUB),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        // Right Clickable 1P vs AI Opponent Selector Card (`DUEL_AI_SELECTOR_RECT`)
        let ai_hov = self.hovered_hit == Some(UiHit::DuelCycleAiKind);
        let is_elite = self.duel_ai_kind != 0;
        let ai_bg = if is_elite {
            if ai_hov { 0xDBEAFE } else { COL_BLUE_TINT }
        } else if ai_hov {
            0xFEF3C7
        } else {
            COL_WARM_BG
        };
        let ai_border = if is_elite {
            COL_BLUE_ACTION
        } else {
            COL_WARM_BORDER
        };
        painter.fill_rounded_rect(
            DUEL_AI_SELECTOR_RECT.x,
            DUEL_AI_SELECTOR_RECT.y,
            DUEL_AI_SELECTOR_RECT.w,
            DUEL_AI_SELECTOR_RECT.h,
            10.0,
            Rgba::rgb(ai_bg),
        );
        painter.stroke_rounded_rect(
            DUEL_AI_SELECTOR_RECT.x,
            DUEL_AI_SELECTOR_RECT.y,
            DUEL_AI_SELECTOR_RECT.w,
            DUEL_AI_SELECTOR_RECT.h,
            10.0,
            Rgba::rgb(ai_border),
            StrokeStyle::solid(if is_elite { 1.5 } else { 1.2 }),
        );
        draw_fitted_text(
            painter,
            "1P 挑战对手 AI (点击循环切换)",
            DUEL_AI_SELECTOR_RECT.x + 12.0,
            DUEL_AI_SELECTOR_RECT.y + 17.0,
            224.0,
            TextStyle {
                size_px: 11.5,
                weight_bold: true,
                color: Rgba::rgb(if is_elite {
                    COL_BLUE_HOVER
                } else {
                    COL_WARM_TITLE
                }),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        let ai_line = format!(
            "{} · {}",
            self.bot_display_name(self.duel_ai_kind),
            self.bot_display_title(self.duel_ai_kind)
        );
        draw_fitted_text(
            painter,
            &ai_line,
            DUEL_AI_SELECTOR_RECT.x + 12.0,
            DUEL_AI_SELECTOR_RECT.y + 38.0,
            224.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        let route_hint = if is_elite {
            "自动创建 T0.5 服务端高阶 AI 房"
        } else {
            "纯本地零延迟运行 (离线秒开)"
        };
        draw_fitted_text(
            painter,
            route_hint,
            DUEL_AI_SELECTOR_RECT.x + 12.0,
            DUEL_AI_SELECTOR_RECT.y + 56.0,
            224.0,
            TextStyle {
                size_px: 10.6,
                weight_bold: false,
                color: Rgba::rgb(if is_elite {
                    COL_BLUE_ACTION
                } else {
                    COL_WARM_TEXT
                }),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        // Bottom Rules Bar
        painter.fill_rounded_rect(22.0, 356.0, 716.0, 54.0, 10.0, Rgba::rgb(COL_HEADER_BG));
        painter.stroke_rounded_rect(
            22.0,
            356.0,
            716.0,
            54.0,
            10.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.0),
        );

        let brawl_text=self.pending_mode.label();
        self.draw_rule_capsule(
            painter,
            DUEL_RULE_BRAWL_RECT,
            brawl_text,
            self.pending_mode!=tank_core::MatchMode::Classic,
            COL_ORANGE_TINT,
            COL_ORANGE_BRAWL,
            self.hovered_hit == Some(UiHit::DuelToggleBrawl),
        );

        let maze_text = if self.pending_large_maze {
            "★ 10×7 大迷宫"
        } else {
            "□ 10×7 大迷宫"
        };
        self.draw_rule_capsule(
            painter,
            DUEL_RULE_MAZE_RECT,
            maze_text,
            self.pending_large_maze,
            COL_BLUE_TINT,
            COL_BLUE_ACTION,
            self.hovered_hit == Some(UiHit::DuelToggleLargeMaze),
        );

        let mouse_mode = self.session.mouse().mode();
        let mouse_label = match mouse_mode {
            MouseMode::Off => "鼠标: 关 (纯键盘)",
            MouseMode::Classic => "鼠标: 4399经典瞬转",
            MouseMode::New => "鼠标: 4399新版智能",
        };
        let (m_tint, m_accent) = match mouse_mode {
            MouseMode::Off => (COL_CARD_BG, COL_BORDER),
            MouseMode::Classic => (COL_RED_TINT, COL_RED_4399),
            MouseMode::New => (COL_BLUE_TINT, COL_BLUE_ACTION),
        };
        self.draw_rule_capsule(
            painter,
            DUEL_RULE_MOUSE_RECT,
            mouse_label,
            mouse_mode != MouseMode::Off,
            m_tint,
            m_accent,
            self.hovered_hit == Some(UiHit::DuelCycleMouse),
        );

        draw_primary_red_button(
            painter,
            DUEL_START_RECT,
            "开始对局 (Enter)",
            17.0,
            self.hovered_hit == Some(UiHit::DuelStartMatch),
        );
        draw_secondary_outline_button(
            painter,
            DUEL_RESUME_RECT,
            "继续当前对局 (Esc)",
            14.2,
            self.hovered_hit == Some(UiHit::DuelResumeMatch),
        );
    }

    // --- Tab 2: 多人/联机 (双子页签: 2A 自由编队 | 2B 在线联机大厅) ---

    fn draw_tab_multi(&self, painter: &mut dyn Painter) {
        for (rect, sub, label) in [
            (
                MULTI_SUBTAB_BUILDER_RECT,
                MultiSubTab::FreeBuilder,
                "本地/AI 自由编队 (2-8P)",
            ),
            (
                MULTI_SUBTAB_ONLINE_RECT,
                MultiSubTab::OnlineLobby,
                "在线联机大厅",
            ),
        ] {
            let active = self.multi_subtab == sub;
            let hov = self.hovered_hit == Some(UiHit::MultiSwitchSubTab(sub));
            let (bg, fg, border) = if active {
                (COL_RED_TINT, COL_RED_4399, COL_RED_4399)
            } else if hov {
                (COL_HEADER_BG, COL_TEXT_MAIN, 0x94A3B8)
            } else {
                (COL_SUB_BG, COL_TEXT_SUB, COL_BORDER)
            };
            painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 7.5, Rgba::rgb(bg));
            painter.stroke_rounded_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                7.5,
                Rgba::rgb(border),
                StrokeStyle::solid(if active { 1.6 } else { 1.0 }),
            );
            let (cx, cy) = rect.center();
            draw_fitted_text(
                painter,
                label,
                cx,
                cy,
                rect.w - 16.0,
                TextStyle {
                    size_px: 12.6,
                    weight_bold: true,
                    color: Rgba::rgb(fg),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        match self.multi_subtab {
            MultiSubTab::FreeBuilder => self.draw_subtab_builder(painter),
            MultiSubTab::OnlineLobby => self.draw_subtab_online_lobby(painter),
        }
    }

    fn draw_subtab_builder(&self, painter: &mut dyn Painter) {
        // Right side of subtab bar: Tank count stepper (`2..=8`)
        draw_fitted_text(
            painter,
            "参战人数:",
            524.0,
            85.0,
            66.0,
            TextStyle {
                size_px: 12.4,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_SUB),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        draw_mini_stepper_btn(
            painter,
            BUILDER_COUNT_DEC_RECT,
            "−",
            self.builder_count > 2,
            self.hovered_hit == Some(UiHit::BuilderCountDec),
        );
        draw_mini_stepper_btn(
            painter,
            BUILDER_COUNT_INC_RECT,
            "+",
            self.builder_count < 8,
            self.hovered_hit == Some(UiHit::BuilderCountInc),
        );
        let cnt_str = format!("{} 人", self.builder_count);
        draw_fitted_text(
            painter,
            &cnt_str,
            666.0,
            85.0,
            64.0,
            TextStyle {
                size_px: 13.8,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        // Quick Formation Templates Row
        draw_fitted_text(
            painter,
            "快捷编队:",
            24.0,
            121.0,
            76.0,
            TextStyle {
                size_px: 12.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_SUB),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        for (idx, &(tpl, label)) in BUILDER_TEMPLATES.iter().enumerate() {
            let r = builder_template_rect(idx);
            let hov = self.hovered_hit == Some(UiHit::BuilderApplyTemplate(tpl));
            painter.fill_rounded_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                6.5,
                Rgba::rgb(if hov { COL_BLUE_TINT } else { COL_SUB_BG }),
            );
            painter.stroke_rounded_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                6.5,
                Rgba::rgb(if hov { COL_BLUE_ACTION } else { COL_BORDER }),
                StrokeStyle::solid(1.0),
            );
            let (cx, cy) = r.center();
            draw_fitted_text(
                painter,
                label,
                cx,
                cy,
                r.w - 10.0,
                TextStyle {
                    size_px: 11.6,
                    weight_bold: true,
                    color: Rgba::rgb(if hov { COL_BLUE_HOVER } else { COL_TEXT_MAIN }),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        // 8 Seat Cards (2 columns x 4 rows)
        for slot in 0..8 {
            let card = builder_seat_card_rect(slot);
            if slot >= self.builder_count {
                let hov = self.hovered_hit == Some(UiHit::BuilderActivateSeat(slot));
                painter.fill_rounded_rect(
                    card.x,
                    card.y,
                    card.w,
                    card.h,
                    8.0,
                    Rgba::rgb(if hov { COL_HEADER_BG } else { 0xFAFBFD }),
                );
                painter.stroke_rounded_rect(
                    card.x,
                    card.y,
                    card.w,
                    card.h,
                    8.0,
                    Rgba::rgb(COL_BORDER_SOFT),
                    StrokeStyle::solid(1.0),
                );
                let (cx, cy) = card.center();
                let empty_lbl = format!("#{} 空席位 (点击开启)", slot + 1);
                draw_fitted_text(
                    painter,
                    &empty_lbl,
                    cx,
                    cy,
                    card.w - 20.0,
                    TextStyle {
                        size_px: 11.5,
                        weight_bold: false,
                        color: Rgba::rgb(COL_TEXT_MUTED),
                        align: TextAlign::Center,
                        baseline: TextBaseline::Middle,
                    },
                );
                continue;
            }

            let seat = self.builder_seats[slot];
            let accent = seat
                .team
                .map_or_else(|| TankColors::player(slot, false).turret, |t| TankColors::for_team(t).turret);

            painter.fill_rounded_rect(card.x, card.y, card.w, card.h, 8.0, Rgba::rgb(COL_CARD_BG));
            painter.stroke_rounded_rect(
                card.x,
                card.y,
                card.w,
                card.h,
                8.0,
                Rgba::rgb(COL_BORDER),
                StrokeStyle::solid(1.1),
            );
            painter.fill_rounded_rect(
                card.x + 2.0,
                card.y + 6.0,
                4.0,
                card.h - 12.0,
                2.0,
                Rgba::rgb(accent),
            );

            let num_lbl = format!("#{}", slot + 1);
            draw_fitted_text(
                painter,
                &num_lbl,
                card.x + 22.0,
                card.y + card.h * 0.5,
                28.0,
                TextStyle {
                    size_px: 12.5,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_SUB),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );

            // Controller capsule
            let ctrl_r = builder_seat_control_rect(slot);
            let ctrl_hov = self.hovered_hit == Some(UiHit::BuilderSeatControl(slot));
            let (ctrl_text, is_human, is_elite): (String, bool, bool) = match seat.control {
                BuilderControl::Human(0) => ("★ 1P 真人 (WASD/鼠标/触屏)".to_owned(), true, false),
                BuilderControl::Human(1) => ("★ 2P 真人 (方向键+M)".to_owned(), true, false),
                BuilderControl::Human(_) => ("★ 3P 真人 (IJKL+O)".to_owned(), true, false),
                BuilderControl::Bot(0) => ("AI: Laika (原版本地)".to_owned(), false, false),
                BuilderControl::Bot(k) => (
                    format!("AI: {} (高阶联机)", self.bot_display_name(k)),
                    false,
                    true,
                ),
            };
            let ctrl_bg = if is_human {
                if ctrl_hov { 0xFEF3C7 } else { COL_WARM_BG }
            } else if is_elite {
                if ctrl_hov { 0xDBEAFE } else { COL_BLUE_TINT }
            } else if ctrl_hov {
                COL_HEADER_BG
            } else {
                COL_SUB_BG
            };
            let ctrl_border = if is_human {
                0xF59E0B
            } else if is_elite {
                COL_BLUE_ACTION
            } else {
                COL_BORDER
            };
            painter.fill_rounded_rect(ctrl_r.x, ctrl_r.y, ctrl_r.w, ctrl_r.h, 6.5, Rgba::rgb(ctrl_bg));
            painter.stroke_rounded_rect(
                ctrl_r.x,
                ctrl_r.y,
                ctrl_r.w,
                ctrl_r.h,
                6.5,
                Rgba::rgb(ctrl_border),
                StrokeStyle::solid(1.0),
            );
            let (ccx, ccy) = ctrl_r.center();
            draw_fitted_text(
                painter,
                &ctrl_text,
                ccx,
                ccy,
                ctrl_r.w - 12.0,
                TextStyle {
                    size_px: 11.6,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_MAIN),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );

            // Team faction capsule
            let team_r = builder_seat_team_rect(slot);
            let team_hov = self.hovered_hit == Some(UiHit::BuilderSeatTeam(slot));
            draw_team_capsule(painter, team_r, seat.team, accent, team_hov);
        }

        // Rules & Validation Strip
        painter.fill_rounded_rect(22.0, 362.0, 716.0, 50.0, 9.0, Rgba::rgb(COL_HEADER_BG));
        painter.stroke_rounded_rect(
            22.0,
            362.0,
            716.0,
            50.0,
            9.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.0),
        );

        self.draw_rule_capsule(
            painter,
            BUILDER_RULE_BRAWL_RECT,
            self.pending_mode.label(),
            self.pending_mode!=tank_core::MatchMode::Classic,
            COL_ORANGE_TINT,
            COL_ORANGE_BRAWL,
            self.hovered_hit == Some(UiHit::BuilderToggleBrawl),
        );
        self.draw_rule_capsule(
            painter,
            BUILDER_RULE_MAZE_RECT,
            &{
                let (w, h) = tank_core::MazeOptions::large_dims(self.builder_count);
                if self.builder_count >= 5 {
                    format!("★ {w}×{h} 大迷宫·5人起")
                } else {
                    format!("{} {w}×{h} 大迷宫", if self.pending_large_maze { "★" } else { "□" })
                }
            },
            tank_core::MazeOptions::uses_large(self.builder_count, self.pending_large_maze),
            COL_BLUE_TINT,
            COL_BLUE_ACTION,
            self.hovered_hit == Some(UiHit::BuilderToggleLargeMaze),
        );

        let teams_arr = self.builder_teams_slice();
        let factions = count_distinct_factions(&teams_arr, self.builder_count);
        let has_elite = self.builder_seats[..self.builder_count]
            .iter()
            .any(|s| matches!(s.control, BuilderControl::Bot(k) if k != 0));
        let (status_txt, status_col) = if factions < 2 {
            (
                "⚠ 阵营不足 2 个，请点击席位右侧阵营胶囊调整".to_owned(),
                COL_RED_4399,
            )
        } else if has_elite {
            (
                format!("• {factions} 阵营 · 含高阶 AI (自动建 T0.5 联机房)"),
                COL_BLUE_HOVER,
            )
        } else {
            (
                format!("• {factions} 阵营就绪 · 全友伤 · 本地零延迟秒开"),
                COL_GREEN_OK,
            )
        };
        draw_fitted_text(
            painter,
            &status_txt,
            398.0,
            387.0,
            330.0,
            TextStyle {
                size_px: 11.8,
                weight_bold: true,
                color: Rgba::rgb(status_col),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        draw_primary_red_button(
            painter,
            BUILDER_START_RECT,
            "开始自由编队对战 (Enter)",
            16.0,
            self.hovered_hit == Some(UiHit::BuilderStartMatch),
        );
        draw_secondary_outline_button(
            painter,
            BUILDER_RESUME_RECT,
            "继续当前对局 (Esc)",
            13.8,
            self.hovered_hit == Some(UiHit::DuelResumeMatch),
        );
    }

    fn draw_subtab_online_lobby(&self, painter: &mut dyn Painter) {
        let conn_state = self.net_client.state();
        let connected = conn_state != NetConnState::Disconnected;
        let is_host = self.net_client.is_host();

        // Connection status badge at top-right of subtab header
        let (st_text, st_bg, st_fg) = match conn_state {
            NetConnState::Disconnected => ("未连接服务器".to_owned(), COL_HEADER_BG, COL_TEXT_SUB),
            NetConnState::Connecting => ("正在握手连接...".to_owned(), COL_WARM_BG, COL_WARM_TITLE),
            NetConnState::InLobby => (
                format!(
                    "已入房: {} ({})",
                    self.net_client.room_id(),
                    if is_host { "房主" } else { "成员" }
                ),
                COL_GREEN_TINT,
                COL_GREEN_OK,
            ),
            NetConnState::InMatch => (
                format!("对局进行中: {}", self.net_client.room_id()),
                COL_BLUE_TINT,
                COL_BLUE_HOVER,
            ),
        };
        painter.fill_rounded_rect(488.0, 70.0, 250.0, 30.0, 7.5, Rgba::rgb(st_bg));
        draw_fitted_text(
            painter,
            &st_text,
            613.0,
            85.0,
            234.0,
            TextStyle {
                size_px: 12.0,
                weight_bold: true,
                color: Rgba::rgb(st_fg),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        // Field captions + 3 Canvas IME Text Inputs + Role Toggle
        for (x, label) in [
            (24.0, "服务器 WS 地址"),
            (308.0, "房间号"),
            (444.0, "玩家昵称"),
            (586.0, "入房身份"),
        ] {
            draw_fitted_text(
                painter,
                label,
                x,
                114.0,
                140.0,
                TextStyle {
                    size_px: 11.0,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_SUB),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        self.draw_canvas_input_field(
            painter,
            LOBBY_FIELD_WS_RECT,
            FIELD_ID_WS_URL,
            &self.online_ws_url,
            DEFAULT_WS_URL,
            !connected,
        );
        self.draw_canvas_input_field(
            painter,
            LOBBY_FIELD_ROOM_RECT,
            FIELD_ID_ROOM_ID,
            &self.online_room_id,
            "room1",
            !connected,
        );
        self.draw_canvas_input_field(
            painter,
            LOBBY_FIELD_NAME_RECT,
            FIELD_ID_NICKNAME,
            &self.online_player_name,
            "玩家1",
            !connected,
        );

        let role_label = if self.online_role == SeatRole::Spectator {
            "身份: 观战席"
        } else {
            "身份: 参战席"
        };
        self.draw_rule_capsule(
            painter,
            LOBBY_ROLE_RECT,
            role_label,
            self.online_role == SeatRole::Human,
            COL_BLUE_TINT,
            COL_BLUE_ACTION,
            !connected && self.hovered_hit == Some(UiHit::LobbyToggleRole),
        );

        // Toolbar Row: Connect/Disconnect + Copy Invite + Host Room Cap + Host Add/Remove AI
        let conn_hov = self.hovered_hit == Some(UiHit::LobbyConnectOrDisconnect);
        let (conn_lbl, conn_bg) = if connected {
            (
                "断开连接",
                if conn_hov { COL_RED_HOVER } else { COL_RED_4399 },
            )
        } else {
            (
                "连接房间",
                if conn_hov {
                    COL_BLUE_HOVER
                } else {
                    COL_BLUE_ACTION
                },
            )
        };
        painter.fill_rounded_rect(
            LOBBY_CONNECT_RECT.x,
            LOBBY_CONNECT_RECT.y,
            LOBBY_CONNECT_RECT.w,
            LOBBY_CONNECT_RECT.h,
            7.5,
            Rgba::rgb(conn_bg),
        );
        let (ccx, ccy) = LOBBY_CONNECT_RECT.center();
        draw_fitted_text(
            painter,
            conn_lbl,
            ccx,
            ccy,
            LOBBY_CONNECT_RECT.w - 14.0,
            TextStyle {
                size_px: 12.6,
                weight_bold: true,
                color: Rgba::WHITE,
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        draw_secondary_outline_button(
            painter,
            LOBBY_INVITE_RECT,
            "复制邀请链接",
            12.0,
            self.hovered_hit == Some(UiHit::LobbyCopyInvite),
        );

        let cfg = self.net_client.room_config();
        let host_editable = conn_state == NetConnState::InLobby && is_host;
        draw_fitted_text(
            painter,
            "席位:",
            328.0,
            182.0,
            42.0,
            TextStyle {
                size_px: 11.4,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_SUB),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        draw_mini_stepper_btn(
            painter,
            LOBBY_CAP_DEC_RECT,
            "−",
            host_editable && cfg.max_tanks > 2,
            self.hovered_hit == Some(UiHit::LobbyHostCapDec),
        );
        draw_mini_stepper_btn(
            painter,
            LOBBY_CAP_INC_RECT,
            "+",
            host_editable && cfg.max_tanks < 8,
            self.hovered_hit == Some(UiHit::LobbyHostCapInc),
        );
        let cap_str = format!("{}席", cfg.max_tanks.clamp(2, 8));
        draw_fitted_text(
            painter,
            &cap_str,
            430.0,
            182.0,
            48.0,
            TextStyle {
                size_px: 12.2,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        let bot_lbl = format!("AI: {}", self.bot_display_name(self.lobby_add_bot_kind));
        self.draw_rule_capsule(
            painter,
            LOBBY_BOT_KIND_RECT,
            &bot_lbl,
            self.lobby_add_bot_kind != 0,
            COL_BLUE_TINT,
            COL_BLUE_ACTION,
            self.hovered_hit == Some(UiHit::LobbyCycleAddBotKind),
        );
        draw_mini_stepper_btn(
            painter,
            LOBBY_ADD_BOT_RECT,
            "+AI",
            host_editable,
            self.hovered_hit == Some(UiHit::LobbyHostAddBot),
        );
        draw_mini_stepper_btn(
            painter,
            LOBBY_REM_BOT_RECT,
            "-AI",
            host_editable,
            self.hovered_hit == Some(UiHit::LobbyHostRemoveBot),
        );

        // Live 8-Seat Lobby Grid
        let seats = self.net_client.seats();
        let your_slot = self.net_client.your_slot();
        let max_tanks = usize::from(cfg.max_tanks.clamp(2, 8));
        for slot in 0..8 {
            let card = lobby_seat_card_rect(slot);
            let seat_opt = seats.get(slot).filter(|s| s.occupied);
            let within_cap = slot < max_tanks;

            if let Some(seat) = seat_opt {
                let is_me = your_slot == Some(seat.slot);
                let accent = seat.team.map_or_else(
                    || TankColors::player(slot, false).turret,
                    |t| TankColors::for_team(t).turret,
                );
                painter.fill_rounded_rect(
                    card.x,
                    card.y,
                    card.w,
                    card.h,
                    7.0,
                    Rgba::rgb(if is_me { COL_WARM_BG } else { COL_CARD_BG }),
                );
                painter.stroke_rounded_rect(
                    card.x,
                    card.y,
                    card.w,
                    card.h,
                    7.0,
                    Rgba::rgb(if is_me { 0xF59E0B } else { COL_BORDER }),
                    StrokeStyle::solid(if is_me { 1.4 } else { 1.0 }),
                );
                painter.fill_rounded_rect(
                    card.x + 2.0,
                    card.y + 5.0,
                    3.5,
                    card.h - 10.0,
                    1.7,
                    Rgba::rgb(accent),
                );

                let role_tag = match seat.role {
                    SeatRole::Human => {
                        if is_me {
                            "你"
                        } else {
                            "真人"
                        }
                    }
                    SeatRole::ServerLaika => "AI",
                    SeatRole::BotBridge => "SDK",
                    SeatRole::Spectator => "观战",
                };
                let ready_tag = if seat.ready { "已准备" } else { "未准备" };
                let info = format!("#{} [{}] {} · {}", slot + 1, role_tag, seat.name, ready_tag);
                draw_fitted_text(
                    painter,
                    &info,
                    card.x + 12.0,
                    card.y + card.h * 0.5,
                    240.0,
                    TextStyle {
                        size_px: 11.6,
                        weight_bold: true,
                        color: Rgba::rgb(COL_TEXT_MAIN),
                        align: TextAlign::Left,
                        baseline: TextBaseline::Middle,
                    },
                );

                let team_r = lobby_seat_team_rect(slot);
                let team_hov =
                    host_editable && self.hovered_hit == Some(UiHit::LobbySeatTeam(slot));
                draw_team_capsule(painter, team_r, seat.team, accent, team_hov);
            } else {
                painter.fill_rounded_rect(
                    card.x,
                    card.y,
                    card.w,
                    card.h,
                    7.0,
                    Rgba::rgb(if within_cap { COL_SUB_BG } else { 0xFAFBFD }),
                );
                painter.stroke_rounded_rect(
                    card.x,
                    card.y,
                    card.w,
                    card.h,
                    7.0,
                    Rgba::rgb(COL_BORDER_SOFT),
                    StrokeStyle::solid(1.0),
                );
                let txt = if !connected {
                    format!("#{} 等待连接房间...", slot + 1)
                } else if within_cap {
                    format!("#{} 空闲席位 (等待加入或 +AI)", slot + 1)
                } else {
                    format!("#{} 未开放席位", slot + 1)
                };
                draw_fitted_text(
                    painter,
                    &txt,
                    card.x + 14.0,
                    card.y + card.h * 0.5,
                    card.w - 24.0,
                    TextStyle {
                        size_px: 11.2,
                        weight_bold: false,
                        color: Rgba::rgb(COL_TEXT_MUTED),
                        align: TextAlign::Left,
                        baseline: TextBaseline::Middle,
                    },
                );
            }
        }

        // Room Rules + Error / RTT Status Row
        self.draw_rule_capsule(
            painter,
            LOBBY_BRAWL_RECT,
            if cfg.brawl_mode {"旧乱斗"} else {cfg.mode.label()},
            cfg.brawl_mode || cfg.mode!=tank_core::MatchMode::Classic,
            COL_ORANGE_TINT,
            COL_ORANGE_BRAWL,
            host_editable && self.hovered_hit == Some(UiHit::LobbyHostToggleBrawl),
        );
        self.draw_rule_capsule(
            painter,
            LOBBY_MAZE_RECT,
            if cfg.large_maze {
                "★ 大迷宫: 开"
            } else if cfg.max_tanks >= 5 {
                "□ 大迷宫: 5人起开"
            } else {
                "□ 大迷宫: 关"
            },
            cfg.large_maze,
            COL_BLUE_TINT,
            COL_BLUE_ACTION,
            host_editable && self.hovered_hit == Some(UiHit::LobbyHostToggleLargeMaze),
        );

        if let Some(err) = self.net_client.last_error() {
            painter.fill_rounded_rect(358.0, 386.0, 380.0, 32.0, 7.0, Rgba::rgb(COL_RED_TINT));
            painter.stroke_rounded_rect(
                358.0,
                386.0,
                380.0,
                32.0,
                7.0,
                Rgba::rgb(COL_RED_4399),
                StrokeStyle::solid(1.1),
            );
            draw_fitted_text(
                painter,
                err,
                368.0,
                402.0,
                360.0,
                TextStyle {
                    size_px: 11.4,
                    weight_bold: true,
                    color: Rgba::rgb(COL_RED_4399),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        } else {
            let hint = if host_editable {
                "房主提示: 点击席位右侧胶囊可分组阵营，全员准备后点击「开始对局」"
            } else if conn_state == NetConnState::InLobby {
                "提示: 点击下方「准备」等待房主开始对局"
            } else {
                "提示: 点击上方输入框可键入服务器地址、房间号与中文昵称"
            };
            draw_fitted_text(
                painter,
                hint,
                362.0,
                402.0,
                374.0,
                TextStyle {
                    size_px: 11.2,
                    weight_bold: false,
                    color: Rgba::rgb(COL_TEXT_SUB),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        // Bottom Action Buttons: Ready + Host Start + Resume
        let my_ready = your_slot
            .and_then(|s| seats.get(usize::from(s)))
            .is_some_and(|seat| seat.ready);
        let can_ready = conn_state == NetConnState::InLobby && your_slot.is_some();
        let ready_hov = can_ready && self.hovered_hit == Some(UiHit::LobbyToggleReady);
        let (r_bg, r_fg, r_border) = if !can_ready {
            (COL_HEADER_BG, COL_TEXT_MUTED, COL_BORDER)
        } else if my_ready {
            (
                if ready_hov { 0xDCFCE7 } else { COL_GREEN_TINT },
                COL_GREEN_OK,
                COL_GREEN_OK,
            )
        } else {
            (
                if ready_hov { 0xDBEAFE } else { COL_BLUE_TINT },
                COL_BLUE_HOVER,
                COL_BLUE_ACTION,
            )
        };
        painter.fill_rounded_rect(
            LOBBY_READY_RECT.x,
            LOBBY_READY_RECT.y,
            LOBBY_READY_RECT.w,
            LOBBY_READY_RECT.h,
            9.0,
            Rgba::rgb(r_bg),
        );
        painter.stroke_rounded_rect(
            LOBBY_READY_RECT.x,
            LOBBY_READY_RECT.y,
            LOBBY_READY_RECT.w,
            LOBBY_READY_RECT.h,
            9.0,
            Rgba::rgb(r_border),
            StrokeStyle::solid(1.4),
        );
        let (rcx, rcy) = LOBBY_READY_RECT.center();
        draw_fitted_text(
            painter,
            if my_ready {
                "★ 已准备 (点击取消)"
            } else {
                "准备参战"
            },
            rcx,
            rcy,
            LOBBY_READY_RECT.w - 18.0,
            TextStyle {
                size_px: 14.0,
                weight_bold: true,
                color: Rgba::rgb(r_fg),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        let occupied_cnt = seats.iter().filter(|s| s.occupied).count();
        let can_start = host_editable && occupied_cnt >= 2;
        if can_start {
            draw_primary_red_button(
                painter,
                LOBBY_START_RECT,
                "房主开始对局",
                15.2,
                self.hovered_hit == Some(UiHit::LobbyHostStartMatch),
            );
        } else {
            painter.fill_rounded_rect(
                LOBBY_START_RECT.x,
                LOBBY_START_RECT.y,
                LOBBY_START_RECT.w,
                LOBBY_START_RECT.h,
                9.0,
                Rgba::rgb(COL_HEADER_BG),
            );
            painter.stroke_rounded_rect(
                LOBBY_START_RECT.x,
                LOBBY_START_RECT.y,
                LOBBY_START_RECT.w,
                LOBBY_START_RECT.h,
                9.0,
                Rgba::rgb(COL_BORDER),
                StrokeStyle::solid(1.0),
            );
            let (scx, scy) = LOBBY_START_RECT.center();
            let lbl = if !connected {
                "请先连接房间"
            } else if !is_host {
                "等待房主开始对局"
            } else {
                "需至少 2 人入座开局"
            };
            draw_fitted_text(
                painter,
                lbl,
                scx,
                scy,
                LOBBY_START_RECT.w - 18.0,
                TextStyle {
                    size_px: 13.5,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_MUTED),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        }

        draw_secondary_outline_button(
            painter,
            LOBBY_RESUME_RECT,
            "返回舞台 (Esc)",
            13.6,
            self.hovered_hit == Some(UiHit::DuelResumeMatch),
        );
    }

    fn draw_canvas_input_field(
        &self,
        painter: &mut dyn Painter,
        rect: UiRect,
        field_id: u8,
        value: &str,
        placeholder: &str,
        editable: bool,
    ) {
        let focused = self.focused_field == Some(field_id) && editable;
        let hov = editable && self.hovered_hit == Some(UiHit::LobbyFocusField(field_id));
        let bg = if !editable {
            COL_HEADER_BG
        } else if focused {
            COL_BLUE_TINT
        } else {
            COL_CARD_BG
        };
        let border = if focused {
            COL_BLUE_ACTION
        } else if hov {
            0x94A3B8
        } else {
            COL_BORDER
        };
        painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 7.0, Rgba::rgb(bg));
        painter.stroke_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            7.0,
            Rgba::rgb(border),
            StrokeStyle::solid(if focused { 1.8 } else { 1.1 }),
        );
        let shown = if value.is_empty() { placeholder } else { value };
        let fg = if value.is_empty() {
            COL_TEXT_MUTED
        } else if !editable {
            COL_TEXT_SUB
        } else {
            COL_TEXT_MAIN
        };
        draw_fitted_text(
            painter,
            shown,
            rect.x + 10.0,
            rect.y + rect.h * 0.5,
            rect.w - 20.0,
            TextStyle {
                size_px: 12.2,
                weight_bold: focused,
                color: Rgba::rgb(fg),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
    }

    // --- Tab 3: 对战设置 (2列 x 7行 紧凑无遮挡网格 + 触屏布局编辑器入口, 严禁任何尾迹开关) ---

    fn draw_tab_settings(&self, painter: &mut dyn Painter) {
        let mouse_mode = self.session.mouse().mode();
        let crate_mult = self.session.crate_interval_mult();
        let crate_speed_txt = if crate_mult > 1.4 {
            "慢 0.5x"
        } else if crate_mult < 0.75 {
            "快 2x"
        } else {
            "标准 1x"
        };
        let smooth_txt = if self.session.use_smooth_collision() {
            "开启 (原版丝滑)"
        } else {
            "关闭 (硬碰撞)"
        };
        let joy_txt = self.touch.config().mode.short_label();
        let float_txt = if self.touch.config().floating_joystick {
            "开启 (左半屏随点)"
        } else {
            "关闭 (固定底座)"
        };

        let left_titles = [
            "鼠标瞄准模式",
            "普通弹匣上限",
            "道具箱同屏上限",
            "道具刷箱速度",
            "贴墙丝滑碰撞",
            "触屏摇杆模式",
            "触屏悬浮摇杆",
        ];
        for (row, &title) in left_titles.iter().enumerate() {
            draw_settings_cell_frame(painter, 0, row, title);
        }

        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(0, 0),
            mouse_mode.label(),
            mouse_mode != MouseMode::Off,
            self.hovered_hit == Some(UiHit::SettingsCycleMouse),
        );
        self.draw_setting_stepper(
            painter,
            0,
            1,
            &format!("{} 发", self.session.max_bullets()),
            self.session.max_bullets() > 1,
            self.session.max_bullets() < 10,
            self.hovered_hit == Some(UiHit::SettingsBulletsDec),
            self.hovered_hit == Some(UiHit::SettingsBulletsInc),
        );
        self.draw_setting_stepper(
            painter,
            0,
            2,
            &format!("{} 个", self.session.crate_max()),
            self.session.crate_max() > 0,
            self.session.crate_max() < 6,
            self.hovered_hit == Some(UiHit::SettingsCrateMaxDec),
            self.hovered_hit == Some(UiHit::SettingsCrateMaxInc),
        );
        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(0, 3),
            crate_speed_txt,
            (crate_mult - 1.0).abs() > 0.1,
            self.hovered_hit == Some(UiHit::SettingsCycleCrateSpeed),
        );
        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(0, 4),
            smooth_txt,
            self.session.use_smooth_collision(),
            self.hovered_hit == Some(UiHit::SettingsToggleSmoothCollision),
        );
        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(0, 5),
            joy_txt,
            false,
            self.hovered_hit == Some(UiHit::SettingsCycleTouchMode),
        );
        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(0, 6),
            float_txt,
            self.touch.config().floating_joystick,
            self.hovered_hit == Some(UiHit::SettingsToggleFloatingStick),
        );

        let right_titles = [
            "画面刷新率档位",
            "头顶名牌三态 (L)",
            "音效静音开关 (U)",
            "主音量大小调节",
            "画面贴图风格 (V)",
            "碰撞探针调试 (P)",
            "触屏虚拟按键显隐",
        ];
        for (row, &title) in right_titles.iter().enumerate() {
            draw_settings_cell_frame(painter, 1, row, title);
        }

        let pacing_txt = format_pacing_setting(self.session.pacing());
        let label_mode = self.session.label_mode();
        let mute_txt = if self.session.audio_muted() {
            "已静音 (U)"
        } else {
            "音效开启 (U)"
        };
        let vol_pct = (self.audio_volume * 100.0).round() as i32;
        let skin_txt = if self.session.use_skin() {
            "4399 原版贴图"
        } else {
            "纯矢量几何"
        };
        let probe_txt = if self.session.show_probes() {
            "开启 (P)"
        } else {
            "关闭"
        };
        let touch_vis_txt = if self.touch.pinned_visible() {
            "常驻显示"
        } else {
            "自动 (触屏唤醒)"
        };

        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(1, 0),
            pacing_txt,
            false,
            self.hovered_hit == Some(UiHit::SettingsCyclePacing),
        );
        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(1, 1),
            label_mode.label(),
            label_mode != LabelMode::Hidden,
            self.hovered_hit == Some(UiHit::SettingsCycleLabelMode),
        );
        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(1, 2),
            mute_txt,
            !self.session.audio_muted(),
            self.hovered_hit == Some(UiHit::SettingsToggleMute),
        );
        self.draw_setting_stepper(
            painter,
            1,
            3,
            &format!("{vol_pct}%"),
            vol_pct > 0,
            vol_pct < 100,
            self.hovered_hit == Some(UiHit::SettingsVolumeDec),
            self.hovered_hit == Some(UiHit::SettingsVolumeInc),
        );
        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(1, 4),
            skin_txt,
            self.session.use_skin(),
            self.hovered_hit == Some(UiHit::SettingsToggleSkin),
        );
        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(1, 5),
            probe_txt,
            self.session.show_probes(),
            self.hovered_hit == Some(UiHit::SettingsToggleProbes),
        );
        self.draw_setting_pill(
            painter,
            settings_cell_pill_rect(1, 6),
            touch_vis_txt,
            self.touch.pinned_visible(),
            self.hovered_hit == Some(UiHit::SettingsToggleTouchPinned),
        );

        if self.coarse_pointer_device {
            let labels = [
                if self.force_landscape_active() || self.native_landscape_active { "竖屏" } else { "横屏" },
                if self.fullscreen_active { "退出全屏" } else { "全屏" },
                "键位编辑", "返回对局",
            ];
            for ((hit, rect), label) in MOBILE_SETTINGS_FOOTER.into_iter().zip(labels) {
                draw_secondary_outline_button(painter, rect, label, 24.0, self.hovered_hit == Some(hit));
            }
            return;
        }
        // Bottom Buttons: Open Visual Touch Layout Editor + Finish & Return
        let ed_hov = self.hovered_hit == Some(UiHit::SettingsOpenTouchEditor);
        painter.fill_rounded_rect(
            SETTINGS_TOUCH_EDITOR_RECT.x,
            SETTINGS_TOUCH_EDITOR_RECT.y,
            SETTINGS_TOUCH_EDITOR_RECT.w,
            SETTINGS_TOUCH_EDITOR_RECT.h,
            9.0,
            Rgba::rgb(if ed_hov { COL_BLUE_HOVER } else { COL_BLUE_ACTION }),
        );
        let (ecx, ecy) = SETTINGS_TOUCH_EDITOR_RECT.center();
        draw_fitted_text(
            painter,
            "打开触屏键位编辑器",
            ecx,
            ecy,
            SETTINGS_TOUCH_EDITOR_RECT.w - 20.0,
            TextStyle {
                size_px: 13.6,
                weight_bold: true,
                color: Rgba::WHITE,
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        let res_hov = self.hovered_hit == Some(UiHit::DuelResumeMatch);
        painter.fill_rounded_rect(
            SETTINGS_RESUME_RECT.x,
            SETTINGS_RESUME_RECT.y,
            SETTINGS_RESUME_RECT.w,
            SETTINGS_RESUME_RECT.h,
            9.0,
            Rgba::rgb(if res_hov { COL_INK_HOVER } else { COL_INK_DARK }),
        );
        let (rcx, rcy) = SETTINGS_RESUME_RECT.center();
        draw_fitted_text(
            painter,
            "完成并返回对局 (Esc)",
            rcx,
            rcy,
            SETTINGS_RESUME_RECT.w - 20.0,
            TextStyle {
                size_px: 13.6,
                weight_bold: true,
                color: Rgba::WHITE,
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_setting_stepper(
        &self,
        painter: &mut dyn Painter,
        col: usize,
        row: usize,
        value_text: &str,
        can_dec: bool,
        can_inc: bool,
        dec_hov: bool,
        inc_hov: bool,
    ) {
        let (dec, inc) = settings_cell_stepper_rects(col, row);
        draw_mini_stepper_btn(painter, dec, "−", can_dec, dec_hov);
        draw_mini_stepper_btn(painter, inc, "+", can_inc, inc_hov);
        let mid_x = 0.5 * (dec.x + dec.w + inc.x);
        let mid_y = dec.y + dec.h * 0.5;
        draw_fitted_text(
            painter,
            value_text,
            mid_x,
            mid_y,
            (inc.x - (dec.x + dec.w) - 6.0).max(24.0),
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }

    // --- Tab 4: 回放工坊 (.ttrep v2 录像列表/导入导出 + 皮肤包/音效包热切换) ---

    fn draw_tab_replay(&self, painter: &mut dyn Painter) {
        draw_fitted_text(
            painter,
            "对局录像库 (.ttrep v2 点击即播 · G 键接管残局)",
            22.0,
            84.0,
            404.0,
            TextStyle {
                size_px: 13.2,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );

        draw_secondary_outline_button(
            painter,
            REPLAY_IMPORT_RECT,
            "导入本地 .ttrep",
            12.0,
            self.hovered_hit == Some(UiHit::ReplayImportLocal),
        );
        draw_secondary_outline_button(
            painter,
            REPLAY_EXPORT_RECT,
            "导出当前/上局",
            12.0,
            self.hovered_hit == Some(UiHit::ReplayExportLatest),
        );
        draw_secondary_outline_button(
            painter,
            REPLAY_REFRESH_RECT,
            "刷新列表",
            12.0,
            self.hovered_hit == Some(UiHit::ReplayRefreshCatalogs),
        );

        let mem_len = self.memory_len();
        let total = mem_len + self.server_replays.len();
        let start = self.replay_page * REPLAY_ROWS_PER_PAGE;

        if total == 0 {
            painter.fill_rounded_rect(22.0, 144.0, 404.0, 280.0, 10.0, Rgba::rgb(COL_SUB_BG));
            painter.stroke_rounded_rect(
                22.0,
                144.0,
                404.0,
                280.0,
                10.0,
                Rgba::rgb(COL_BORDER_SOFT),
                StrokeStyle::solid(1.1),
            );
            draw_fitted_text(
                painter,
                "暂无录像条目",
                224.0,
                256.0,
                340.0,
                TextStyle {
                    size_px: 14.5,
                    weight_bold: true,
                    color: Rgba::rgb(COL_TEXT_SUB),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
            draw_fitted_text(
                painter,
                "打完任意一局自动生成 .ttrep v2，或点击上方「导入本地 .ttrep」",
                224.0,
                286.0,
                364.0,
                TextStyle {
                    size_px: 11.6,
                    weight_bold: false,
                    color: Rgba::rgb(COL_TEXT_MUTED),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Middle,
                },
            );
        } else {
            for row in 0..REPLAY_ROWS_PER_PAGE {
                let idx = start + row;
                if idx >= total {
                    break;
                }
                let r = replay_list_row_rect(row);
                let hov = self.hovered_hit == Some(UiHit::ReplayPlayRow(row));
                let (badge, badge_col, title, subtitle): (&str, u32, &str, &str) =
                    if let Some((title, subtitle)) = self.memory_metadata(idx) {
                        ("内存", COL_RED_4399, title, subtitle)
                    } else {
                        let s = &self.server_replays[idx - mem_len];
                        let sub = if s.subtitle.is_empty() {
                            s.file.as_str()
                        } else {
                            s.subtitle.as_str()
                        };
                        ("归档", COL_BLUE_ACTION, &s.title, sub)
                    };

                painter.fill_rounded_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    8.0,
                    Rgba::rgb(if hov { COL_BLUE_TINT } else { COL_SUB_BG }),
                );
                painter.stroke_rounded_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    8.0,
                    Rgba::rgb(if hov { COL_BLUE_ACTION } else { COL_BORDER_SOFT }),
                    StrokeStyle::solid(if hov { 1.3 } else { 1.0 }),
                );
                painter.fill_rounded_rect(
                    r.x + 8.0,
                    r.y + 10.0,
                    38.0,
                    22.0,
                    5.0,
                    Rgba::rgb(badge_col),
                );
                draw_fitted_text(
                    painter,
                    badge,
                    r.x + 27.0,
                    r.y + 21.0,
                    32.0,
                    TextStyle {
                        size_px: 10.5,
                        weight_bold: true,
                        color: Rgba::WHITE,
                        align: TextAlign::Center,
                        baseline: TextBaseline::Middle,
                    },
                );

                draw_fitted_text(
                    painter,
                    title,
                    r.x + 54.0,
                    r.y + 14.0,
                    r.w - 104.0,
                    TextStyle {
                        size_px: 12.4,
                        weight_bold: true,
                        color: Rgba::rgb(COL_TEXT_MAIN),
                        align: TextAlign::Left,
                        baseline: TextBaseline::Middle,
                    },
                );
                draw_fitted_text(
                    painter,
                    subtitle,
                    r.x + 54.0,
                    r.y + 30.0,
                    r.w - 104.0,
                    TextStyle {
                        size_px: 10.6,
                        weight_bold: false,
                        color: Rgba::rgb(COL_TEXT_MUTED),
                        align: TextAlign::Left,
                        baseline: TextBaseline::Middle,
                    },
                );
                draw_fitted_text(
                    painter,
                    "播放 »",
                    r.x + r.w - 28.0,
                    r.y + r.h * 0.5,
                    44.0,
                    TextStyle {
                        size_px: 11.2,
                        weight_bold: true,
                        color: Rgba::rgb(if hov { COL_BLUE_HOVER } else { COL_TEXT_SUB }),
                        align: TextAlign::Center,
                        baseline: TextBaseline::Middle,
                    },
                );
            }
        }

        // Pagination footer for Left Replay List
        let total_pages = (total.saturating_sub(1) / REPLAY_ROWS_PER_PAGE) + 1;
        draw_mini_stepper_btn(
            painter,
            REPLAY_PREV_PAGE_RECT,
            "« 上一页",
            self.replay_page > 0,
            self.hovered_hit == Some(UiHit::ReplayPagePrev),
        );
        draw_mini_stepper_btn(
            painter,
            REPLAY_NEXT_PAGE_RECT,
            "下一页 »",
            start + REPLAY_ROWS_PER_PAGE < total,
            self.hovered_hit == Some(UiHit::ReplayPageNext),
        );
        let page_txt = format!("第 {}/{total_pages} 页 (共 {total} 条)", self.replay_page + 1);
        draw_fitted_text(
            painter,
            &page_txt,
            224.0,
            457.0,
            190.0,
            TextStyle {
                size_px: 11.6,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_SUB),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );

        // Vertical Divider
        painter.stroke_line(
            437.0,
            76.0,
            437.0,
            476.0,
            Rgba::rgb(COL_BORDER_SOFT),
            StrokeStyle::solid(1.0),
        );

        // Right Column Section 1: Skin Packs (`/api/mods`)
        draw_fitted_text(
            painter,
            "皮肤贴图包热切换",
            448.0,
            88.0,
            208.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        if self.skin_packs.len() > MOD_ROWS_PER_SECTION {
            draw_mini_stepper_btn(
                painter,
                SKIN_PAGE_RECT,
                "翻页 »",
                true,
                self.hovered_hit == Some(UiHit::SkinPageCycle),
            );
        }
        let skin_start = self.skin_page * MOD_ROWS_PER_SECTION;
        for row in 0..MOD_ROWS_PER_SECTION {
            let Some(pack) = self.skin_packs.get(skin_start + row) else {
                break;
            };
            let active = self.selected_skin_id == pack.id;
            let hov = self.hovered_hit == Some(UiHit::SkinSelectRow(row));
            draw_mod_pack_row(painter, skin_mod_row_rect(row), pack, active, hov);
        }

        // Right Column Section 2: Sound Packs (`/api/mods`)
        draw_fitted_text(
            painter,
            "音效语音包热切换",
            448.0,
            272.0,
            208.0,
            TextStyle {
                size_px: 13.0,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        if self.sound_packs.len() > MOD_ROWS_PER_SECTION {
            draw_mini_stepper_btn(
                painter,
                SOUND_PAGE_RECT,
                "翻页 »",
                true,
                self.hovered_hit == Some(UiHit::SoundPageCycle),
            );
        }
        let sound_start = self.sound_page * MOD_ROWS_PER_SECTION;
        for row in 0..MOD_ROWS_PER_SECTION {
            let Some(pack) = self.sound_packs.get(sound_start + row) else {
                break;
            };
            let active = self.selected_sound_id == pack.id;
            let hov = self.hovered_hit == Some(UiHit::SoundSelectRow(row));
            draw_mod_pack_row(painter, sound_mod_row_rect(row), pack, active, hov);
        }

        draw_secondary_outline_button(
            painter,
            WORKSHOP_RESUME_RECT,
            "继续当前对局 (Esc)",
            13.2,
            self.hovered_hit == Some(UiHit::DuelResumeMatch),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rule_capsule(
        &self,
        painter: &mut dyn Painter,
        rect: UiRect,
        text: &str,
        active: bool,
        active_bg: u32,
        accent_rgb: u32,
        hovered: bool,
    ) {
        let bg = if active {
            active_bg
        } else if hovered {
            COL_SUB_BG
        } else {
            COL_CARD_BG
        };
        let border = if active {
            accent_rgb
        } else if hovered {
            0x94A3B8
        } else {
            COL_BORDER
        };
        let fg = if active { accent_rgb } else { COL_TEXT_MAIN };
        painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 8.0, Rgba::rgb(bg));
        painter.stroke_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            8.0,
            Rgba::rgb(border),
            StrokeStyle::solid(if active { 1.6 } else { 1.1 }),
        );
        let (cx, cy) = rect.center();
        draw_fitted_text(
            painter,
            text,
            cx,
            cy,
            rect.w - 14.0,
            TextStyle {
                size_px: 12.4,
                weight_bold: true,
                color: Rgba::rgb(fg),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }

    fn draw_setting_pill(
        &self,
        painter: &mut dyn Painter,
        rect: UiRect,
        label: &str,
        highlighted: bool,
        hovered: bool,
    ) {
        let (bg, fg, border) = if highlighted {
            (
                if hovered { 0xFFE4E6 } else { COL_RED_TINT },
                COL_RED_4399,
                COL_RED_4399,
            )
        } else {
            (
                if hovered { COL_HEADER_BG } else { COL_CARD_BG },
                COL_TEXT_MAIN,
                if hovered { 0x94A3B8 } else { COL_BORDER },
            )
        };
        painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 7.0, Rgba::rgb(bg));
        painter.stroke_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            7.0,
            Rgba::rgb(border),
            StrokeStyle::solid(if highlighted { 1.4 } else { 1.0 }),
        );
        let (cx, cy) = rect.center();
        draw_fitted_text(
            painter,
            label,
            cx,
            cy,
            rect.w - 14.0,
            TextStyle {
                size_px: 11.8,
                weight_bold: true,
                color: Rgba::rgb(fg),
                align: TextAlign::Center,
                baseline: TextBaseline::Middle,
            },
        );
    }
}

// --- Shared Pure Drawing & Data Helpers ---

#[allow(clippy::too_many_arguments)]
fn draw_spawn_locator_pills(
    painter: &mut dyn Painter,
    viewport: Viewport,
    snapshot: &RenderSnapshot,
    player_names: &[String],
    slots: Option<&[SlotRole]>,
    laika: bool,
    opacity: f32,
    shake_backing: (f32, f32),
) {
    if matches!(snapshot.phase(), RoundPhase::Reset { .. }) || snapshot.tanks().is_empty() {
        return;
    }

    let stage_xf = viewport.stage_to_backing();
    let origin = arena_origin(snapshot);
    let arena_xf = arena_stage_view(snapshot, origin, viewport);
    let inv_stage = 1.0 / viewport.stage_scale.max(1e-4);
    let shake_sx = shake_backing.0 * inv_stage;
    let shake_sy = shake_backing.1 * inv_stage;

    let font_size = 10.5_f32;
    let pill_h = 16.0_f32;
    let dot_r = 2.4_f32;
    let pad_x = 5.5_f32;
    let gap = 3.5_f32;

    painter.set_transform(stage_xf);
    for tank in snapshot.tanks().iter().filter(|t| t.alive) {
        let arena_pt = Point::new(
            tank.pose.position.x + origin.x,
            tank.pose.position.y + origin.y,
        );
        let (sx, sy) = arena_xf.apply(arena_pt.x as f32, arena_pt.y as f32);
        let tx = sx + shake_sx;
        let ty = sy + shake_sy;

        let raw_name = player_names
            .get(tank.id)
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(if laika && tank.id == 1 {
                "Laika AI"
            } else {
                "玩家"
            });
        let tag_text: Cow<'_, str> = match slots.and_then(|sl| sl.get(tank.id)) {
            Some(SlotRole::Human(p_idx)) if !raw_name.starts_with('P') => {
                Cow::Owned(format!("P{} {}", p_idx + 1, raw_name))
            }
            _ => Cow::Borrowed(raw_name),
        };

        let tw = painter.measure_text(&tag_text, font_size, true).max(18.0);
        let pill_w = pad_x * 2.0 + dot_r * 2.0 + gap + tw;
        let offset_up =
            (tank.tank_scale as f32 * 44.0 * arena_xf.a).max(12.0) + pill_h * 0.5 + 3.0;
        let cx = tx.clamp(4.0 + pill_w * 0.5, STAGE_WIDTH - 4.0 - pill_w * 0.5);
        let cy = (ty - offset_up).clamp(4.0 + pill_h * 0.5, ARENA_HEIGHT - 4.0 - pill_h * 0.5);
        let px = cx - pill_w * 0.5;
        let py = cy - pill_h * 0.5;

        let accent = TankColors::player_for_snapshot(tank.id, snapshot, laika).turret;
        painter.fill_rounded_rect(
            px,
            py + 1.2,
            pill_w,
            pill_h,
            4.5,
            Rgba::rgba(0x0F172A, 32).scale_alpha(opacity),
        );
        painter.fill_rounded_rect(
            px,
            py,
            pill_w,
            pill_h,
            4.5,
            Rgba::rgba(COL_CARD_BG, 238).scale_alpha(opacity),
        );
        painter.stroke_rounded_rect(
            px,
            py,
            pill_w,
            pill_h,
            4.5,
            Rgba::rgba(accent, 198).scale_alpha(opacity),
            StrokeStyle::solid(1.1),
        );
        painter.fill_circle(
            px + pad_x + dot_r,
            cy,
            dot_r,
            Rgba::rgb(accent).scale_alpha(opacity),
        );
        painter.draw_text(
            &tag_text,
            px + pad_x + dot_r * 2.0 + gap,
            cy,
            TextStyle {
                size_px: font_size,
                weight_bold: true,
                color: Rgba::rgb(COL_TEXT_MAIN).scale_alpha(opacity),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
    }
    painter.set_transform(Affine2d::IDENTITY);
}

fn draw_primary_red_button(
    painter: &mut dyn Painter,
    rect: UiRect,
    label: &str,
    font_px: f32,
    hovered: bool,
) {
    painter.fill_rounded_rect(
        rect.x,
        rect.y + 2.0,
        rect.w,
        rect.h,
        10.0,
        Rgba::rgba(COL_RED_4399, 55),
    );
    painter.fill_rounded_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        10.0,
        Rgba::rgb(if hovered { COL_RED_HOVER } else { COL_RED_4399 }),
    );
    let (cx, cy) = rect.center();
    draw_fitted_text(
        painter,
        label,
        cx,
        cy,
        rect.w - 22.0,
        TextStyle {
            size_px: font_px,
            weight_bold: true,
            color: Rgba::WHITE,
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

fn draw_secondary_outline_button(
    painter: &mut dyn Painter,
    rect: UiRect,
    label: &str,
    font_px: f32,
    hovered: bool,
) {
    painter.fill_rounded_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        8.5,
        Rgba::rgb(if hovered { COL_HEADER_BG } else { COL_CARD_BG }),
    );
    painter.stroke_rounded_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        8.5,
        Rgba::rgb(if hovered { COL_INK_DARK } else { 0x94A3B8 }),
        StrokeStyle::solid(1.3),
    );
    let (cx, cy) = rect.center();
    draw_fitted_text(
        painter,
        label,
        cx,
        cy,
        rect.w - 16.0,
        TextStyle {
            size_px: font_px,
            weight_bold: true,
            color: Rgba::rgb(COL_INK_DARK),
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

fn draw_mini_stepper_btn(
    painter: &mut dyn Painter,
    rect: UiRect,
    label: &str,
    enabled: bool,
    hovered: bool,
) {
    let bg = if !enabled {
        COL_HEADER_BG
    } else if hovered {
        COL_INK_DARK
    } else {
        COL_CARD_BG
    };
    let fg = if !enabled {
        COL_TEXT_MUTED
    } else if hovered {
        COL_CARD_BG
    } else {
        COL_TEXT_MAIN
    };
    painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 6.5, Rgba::rgb(bg));
    painter.stroke_rounded_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        6.5,
        Rgba::rgb(COL_BORDER),
        StrokeStyle::solid(1.0),
    );
    let (cx, cy) = rect.center();
    draw_fitted_text(
        painter,
        label,
        cx,
        cy,
        rect.w - 6.0,
        TextStyle {
            size_px: 12.6,
            weight_bold: true,
            color: Rgba::rgb(fg),
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

fn draw_team_capsule(
    painter: &mut dyn Painter,
    rect: UiRect,
    team: Option<u8>,
    accent: u32,
    hovered: bool,
) {
    let bg = if team.is_some() {
        if hovered { 0xF1F5F9 } else { COL_SUB_BG }
    } else if hovered {
        COL_HEADER_BG
    } else {
        COL_CARD_BG
    };
    painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 6.5, Rgba::rgb(bg));
    painter.stroke_rounded_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        6.5,
        Rgba::rgb(if team.is_some() { accent } else { COL_BORDER }),
        StrokeStyle::solid(if team.is_some() { 1.4 } else { 1.0 }),
    );
    painter.fill_circle(
        rect.x + 12.0,
        rect.y + rect.h * 0.5,
        3.6,
        Rgba::rgb(accent),
    );
    draw_fitted_text(
        painter,
        team_short_label(team),
        rect.x + 21.0 + (rect.w - 27.0) * 0.5,
        rect.y + rect.h * 0.5,
        rect.w - 28.0,
        TextStyle {
            size_px: 11.6,
            weight_bold: true,
            color: Rgba::rgb(COL_TEXT_MAIN),
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

fn draw_settings_cell_frame(painter: &mut dyn Painter, col: usize, row: usize, title: &str) {
    let r = settings_cell_rect(col, row);
    painter.fill_rounded_rect(r.x, r.y, r.w, r.h, 8.0, Rgba::rgb(COL_SUB_BG));
    painter.stroke_rounded_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        8.0,
        Rgba::rgb(COL_BORDER_SOFT),
        StrokeStyle::solid(1.0),
    );
    draw_fitted_text(
        painter,
        title,
        r.x + 12.0,
        r.y + r.h * 0.5,
        162.0,
        TextStyle {
            size_px: 12.5,
            weight_bold: true,
            color: Rgba::rgb(COL_TEXT_MAIN),
            align: TextAlign::Left,
            baseline: TextBaseline::Middle,
        },
    );
}

fn draw_mod_pack_row(
    painter: &mut dyn Painter,
    rect: UiRect,
    pack: &ModPackItem,
    active: bool,
    hovered: bool,
) {
    let bg = if active {
        COL_RED_TINT
    } else if hovered {
        COL_BLUE_TINT
    } else {
        COL_SUB_BG
    };
    let border = if active {
        COL_RED_4399
    } else if hovered {
        COL_BLUE_ACTION
    } else {
        COL_BORDER_SOFT
    };
    painter.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 8.0, Rgba::rgb(bg));
    painter.stroke_rounded_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        8.0,
        Rgba::rgb(border),
        StrokeStyle::solid(if active { 1.5 } else { 1.0 }),
    );
    draw_fitted_text(
        painter,
        &pack.name,
        rect.x + 12.0,
        rect.y + 14.0,
        rect.w - 72.0,
        TextStyle {
            size_px: 12.2,
            weight_bold: true,
            color: Rgba::rgb(COL_TEXT_MAIN),
            align: TextAlign::Left,
            baseline: TextBaseline::Middle,
        },
    );
    let meta = if pack.builtin {
        format!("官方内置 · {}", pack.id)
    } else {
        format!("作者: {} · {}", pack.author, pack.id)
    };
    draw_fitted_text(
        painter,
        &meta,
        rect.x + 12.0,
        rect.y + 30.0,
        rect.w - 72.0,
        TextStyle {
            size_px: 10.4,
            weight_bold: false,
            color: Rgba::rgb(COL_TEXT_MUTED),
            align: TextAlign::Left,
            baseline: TextBaseline::Middle,
        },
    );
    let tag = if active { "● 使用中" } else { "选用" };
    draw_fitted_text(
        painter,
        tag,
        rect.x + rect.w - 32.0,
        rect.y + rect.h * 0.5,
        52.0,
        TextStyle {
            size_px: 11.0,
            weight_bold: true,
            color: Rgba::rgb(if active { COL_RED_4399 } else { COL_BLUE_HOVER }),
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

const fn cycle_opt_team(cur: Option<u8>) -> Option<u8> {
    match cur {
        None => Some(0),
        Some(t) if t < 7 => Some(t + 1),
        Some(_) => None,
    }
}

const fn extra_dom_key_bit(dom_code: &str) -> Option<u8> {
    if eq_bytes(dom_code, "Backspace") {
        Some(EXTRA_BIT_BACKSPACE)
    } else if eq_bytes(dom_code, "KeyZ") {
        Some(EXTRA_BIT_KEY_Z)
    } else if eq_bytes(dom_code, "F11") {
        Some(EXTRA_BIT_F11)
    } else if eq_bytes(dom_code, "BracketLeft") {
        Some(EXTRA_BIT_BRACKET_L)
    } else if eq_bytes(dom_code, "BracketRight") {
        Some(EXTRA_BIT_BRACKET_R)
    } else {
        None
    }
}

const fn eq_bytes(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut i = 0;
    while i < ab.len() {
        if ab[i] != bb[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn format_pacing_setting(pacing: FramePacing) -> &'static str {
    match pacing {
        FramePacing::Auto => "自适应高刷 (Auto)",
        FramePacing::Hz120 => "120 Hz 插值",
        FramePacing::Hz90 => "90 Hz 插值",
        FramePacing::Hz60 => "60 Hz 标准",
        FramePacing::Hz25 => "25 Hz 原生帧",
    }
}

const fn mouse_mode_id(mode: MouseMode) -> &'static str {
    match mode {
        MouseMode::Off => "off",
        MouseMode::Classic => "classic",
        MouseMode::New => "new",
    }
}

fn mouse_mode_from_id(raw: &str) -> Option<MouseMode> {
    match raw.trim() {
        "off" | "Off" => Some(MouseMode::Off),
        "classic" | "Classic" => Some(MouseMode::Classic),
        "new" | "New" => Some(MouseMode::New),
        _ => None,
    }
}

const fn label_mode_id(mode: LabelMode) -> &'static str {
    match mode {
        LabelMode::FloatingTranslucent => "floating",
        LabelMode::CompactNameOnly => "compact",
        LabelMode::Hidden => "hidden",
    }
}

fn label_mode_from_id(raw: &str) -> Option<LabelMode> {
    match raw.trim() {
        "floating" | "FloatingTranslucent" => Some(LabelMode::FloatingTranslucent),
        "compact" | "CompactNameOnly" => Some(LabelMode::CompactNameOnly),
        "hidden" | "Hidden" => Some(LabelMode::Hidden),
        _ => None,
    }
}

const fn bool_json(b: bool) -> &'static str {
    if b {
        "true"
    } else {
        "false"
    }
}

fn format_clean_f64(v: f64) -> String {
    if !v.is_finite() {
        "1.0".to_owned()
    } else {
        v.to_string()
    }
}

fn sanitize_single_line(raw: &str) -> String {
    raw.chars()
        .filter(|&c| c != '\0' && c != '\r' && c != '\n')
        .collect()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn sanitize_filename_stem(raw: &str) -> String {
    let out: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "tank_replay".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn build_invite_url(ws_url: &str, room_id: &str) -> String {
    let clean_room = if room_id.is_empty() { "room1" } else { room_id };
    let enc_room = percent_encode_query(clean_room);
    if let Some(rest) = ws_url.strip_prefix("wss://") {
        let host = rest.trim_end_matches('/');
        format!("https://{host}/?tab=online&room={enc_room}")
    } else if let Some(rest) = ws_url.strip_prefix("ws://") {
        let host = rest.trim_end_matches('/');
        format!("http://{host}/?tab=online&room={enc_room}")
    } else {
        format!("?tab=online&room={enc_room}")
    }
}

fn percent_encode_query(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[usize::from(b >> 4)] as char);
            out.push(HEX[usize::from(b & 0x0F)] as char);
        }
    }
    out
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out.push('"');
}

fn draw_fitted_text(
    painter: &mut dyn Painter,
    text: &str,
    x: f32,
    y: f32,
    max_width: f32,
    mut style: TextStyle,
) {
    if text.is_empty() || max_width <= 2.0 {
        return;
    }
    let measured = painter.measure_text(text, style.size_px, style.weight_bold);
    if measured > max_width && measured > 1e-3 {
        style.size_px = (style.size_px * (max_width / measured)).max(7.5);
    }
    painter.draw_text(text, x, y, style);
}

// --- Zero-`serde` Handwritten JSON Deserializers (`/api/bots`, `/api/mods`, `/api/replays`, Preferences) ---

struct JsonReader<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonReader<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn expect_byte(&mut self, expected: u8) -> Option<()> {
        self.skip_ws();
        if self.peek() == Some(expected) {
            self.pos += 1;
            Some(())
        } else {
            None
        }
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        if self.pos + 4 > self.bytes.len() {
            return None;
        }
        let mut val = 0u16;
        for _ in 0..4 {
            let b = self.bytes[self.pos];
            self.pos += 1;
            let d = match b {
                b'0'..=b'9' => b - b'0',
                b'a'..=b'f' => b - b'a' + 10,
                b'A'..=b'F' => b - b'A' + 10,
                _ => return None,
            };
            val = (val << 4) | u16::from(d);
        }
        Some(val)
    }

    fn parse_string(&mut self) -> Option<String> {
        self.expect_byte(b'"')?;
        let mut raw = Vec::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return String::from_utf8(raw).ok(),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' | b'\\' | b'/' => raw.push(esc),
                        b'b' => raw.push(0x08),
                        b'f' => raw.push(0x0C),
                        b'n' => raw.push(b'\n'),
                        b'r' => raw.push(b'\r'),
                        b't' => raw.push(b'\t'),
                        b'u' => {
                            let u1 = self.parse_hex4()?;
                            let ch = if (0xD800..=0xDBFF).contains(&u1) {
                                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                    return None;
                                }
                                self.pos += 2;
                                let u2 = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&u2) {
                                    return None;
                                }
                                let cp = 0x10000
                                    + (((u32::from(u1) - 0xD800) << 10)
                                        | (u32::from(u2) - 0xDC00));
                                char::from_u32(cp)?
                            } else {
                                char::from_u32(u32::from(u1))?
                            };
                            let mut buf = [0u8; 4];
                            raw.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return None,
                    }
                }
                other => raw.push(other),
            }
        }
        None
    }

    fn parse_bool(&mut self) -> Option<bool> {
        self.skip_ws();
        let rem = &self.bytes[self.pos..];
        if rem.starts_with(b"true") {
            self.pos += 4;
            Some(true)
        } else if rem.starts_with(b"false") {
            self.pos += 5;
            Some(false)
        } else {
            None
        }
    }

    fn parse_f64(&mut self) -> Option<f64> {
        self.skip_ws();
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        let parsed = slice.parse::<f64>().ok()?;
        parsed.is_finite().then_some(parsed)
    }

    fn read_raw_value(&mut self) -> Option<&'a str> {
        self.skip_ws();
        let start = self.pos;
        self.skip_value(0)?;
        self.src.get(start..self.pos)
    }

    fn skip_value(&mut self, depth: u8) -> Option<()> {
        if depth > 24 {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'"' => {
                let _ = self.parse_string()?;
                Some(())
            }
            b't' | b'f' => {
                let _ = self.parse_bool()?;
                Some(())
            }
            b'n' => {
                if self.bytes[self.pos..].starts_with(b"null") {
                    self.pos += 4;
                    Some(())
                } else {
                    None
                }
            }
            b'[' => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Some(());
                }
                loop {
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b']' => {
                            self.pos += 1;
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            b'{' => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Some(());
                }
                loop {
                    let _ = self.parse_string()?;
                    self.expect_byte(b':')?;
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b'}' => {
                            self.pos += 1;
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            _ => {
                let _ = self.parse_f64()?;
                Some(())
            }
        }
    }
}

fn parse_bot_entry_obj(cur: &mut JsonReader<'_>) -> Option<BotCatalogItem> {
    cur.expect_byte(b'{')?;
    cur.skip_ws();
    if cur.peek() == Some(b'}') {
        cur.pos += 1;
        return None;
    }
    let mut kind_opt: Option<u8> = None;
    let mut id = String::new();
    let mut name = String::new();
    let mut title = String::new();
    let mut available = true;

    loop {
        let key = cur.parse_string()?;
        cur.expect_byte(b':')?;
        match key.as_str() {
            "kind" => {
                let v = cur.parse_f64()?;
                if (0.0..=255.0).contains(&v) {
                    kind_opt = Some(v.round() as u8);
                }
            }
            "id" => id = cur.parse_string()?,
            "name" => name = cur.parse_string()?,
            "title" => title = cur.parse_string()?,
            "description" | "desc" => {
                let d = cur.parse_string()?;
                if title.is_empty() {
                    title = d;
                }
            }
            "available" => available = cur.parse_bool()?,
            _ => cur.skip_value(1)?,
        }
        cur.skip_ws();
        match cur.peek()? {
            b',' => cur.pos += 1,
            b'}' => {
                cur.pos += 1;
                break;
            }
            _ => return None,
        }
    }

    let kind = kind_opt?;
    if name.is_empty() {
        name.clone_from(&id);
    }
    if title.is_empty() {
        title = "自定义 Bot".to_owned();
    }
    Some(BotCatalogItem {
        kind,
        id,
        name,
        title,
        available,
    })
}

fn parse_bots_array(cur: &mut JsonReader<'_>) -> Option<Vec<BotCatalogItem>> {
    cur.expect_byte(b'[')?;
    cur.skip_ws();
    let mut out = Vec::new();
    if cur.peek() == Some(b']') {
        cur.pos += 1;
        return Some(out);
    }
    loop {
        if let Some(item) = parse_bot_entry_obj(cur) {
            out.push(item);
        }
        cur.skip_ws();
        match cur.peek()? {
            b',' => cur.pos += 1,
            b']' => {
                cur.pos += 1;
                return Some(out);
            }
            _ => return None,
        }
    }
}

fn parse_bots_json(json: &str) -> Option<Vec<BotCatalogItem>> {
    let mut cur = JsonReader::new(json);
    cur.skip_ws();
    if cur.peek() == Some(b'[') {
        return parse_bots_array(&mut cur);
    }
    cur.expect_byte(b'{')?;
    cur.skip_ws();
    if cur.peek() == Some(b'}') {
        return Some(Vec::new());
    }
    let mut bots = Vec::new();
    loop {
        let key = cur.parse_string()?;
        cur.expect_byte(b':')?;
        if key == "bots" {
            bots = parse_bots_array(&mut cur)?;
        } else {
            cur.skip_value(1)?;
        }
        cur.skip_ws();
        match cur.peek()? {
            b',' => cur.pos += 1,
            b'}' => return Some(bots),
            _ => return None,
        }
    }
}

fn parse_mod_pack_array(cur: &mut JsonReader<'_>) -> Option<Vec<ModPackItem>> {
    cur.expect_byte(b'[')?;
    cur.skip_ws();
    let mut out = Vec::new();
    if cur.peek() == Some(b']') {
        cur.pos += 1;
        return Some(out);
    }
    loop {
        cur.expect_byte(b'{')?;
        cur.skip_ws();
        let mut id = String::new();
        let mut name = String::new();
        let mut author = String::from("Community");
        let mut base_url = String::new();
        let mut builtin = false;
        if cur.peek() != Some(b'}') {
            loop {
                let k = cur.parse_string()?;
                cur.expect_byte(b':')?;
                match k.as_str() {
                    "id" => id = cur.parse_string()?,
                    "name" => name = cur.parse_string()?,
                    "author" => author = cur.parse_string()?,
                    "base_url" | "baseUrl" => base_url = cur.parse_string()?,
                    "builtin" => builtin = cur.parse_bool()?,
                    _ => cur.skip_value(1)?,
                }
                cur.skip_ws();
                match cur.peek()? {
                    b',' => cur.pos += 1,
                    b'}' => break,
                    _ => return None,
                }
            }
        }
        cur.expect_byte(b'}')?;
        if !id.is_empty() {
            if name.is_empty() {
                name.clone_from(&id);
            }
            out.push(ModPackItem {
                id,
                name,
                author,
                base_url,
                builtin,
            });
        }
        cur.skip_ws();
        match cur.peek()? {
            b',' => cur.pos += 1,
            b']' => {
                cur.pos += 1;
                return Some(out);
            }
            _ => return None,
        }
    }
}

fn parse_mods_json(
    json: &str,
) -> Option<(Vec<ModPackItem>, Vec<ModPackItem>, Vec<BotCatalogItem>)> {
    let mut cur = JsonReader::new(json);
    cur.expect_byte(b'{')?;
    cur.skip_ws();
    let mut skins = Vec::new();
    let mut sounds = Vec::new();
    let mut bots = Vec::new();
    if cur.peek() == Some(b'}') {
        return Some((skins, sounds, bots));
    }
    loop {
        let key = cur.parse_string()?;
        cur.expect_byte(b':')?;
        match key.as_str() {
            "skins" => skins = parse_mod_pack_array(&mut cur)?,
            "sounds" => sounds = parse_mod_pack_array(&mut cur)?,
            "bots" => bots = parse_bots_array(&mut cur)?,
            _ => cur.skip_value(1)?,
        }
        cur.skip_ws();
        match cur.peek()? {
            b',' => cur.pos += 1,
            b'}' => return Some((skins, sounds, bots)),
            _ => return None,
        }
    }
}

fn parse_replays_array(cur: &mut JsonReader<'_>) -> Option<Vec<ServerReplayItem>> {
    cur.expect_byte(b'[')?;
    cur.skip_ws();
    let mut out = Vec::new();
    if cur.peek() == Some(b']') {
        cur.pos += 1;
        return Some(out);
    }
    loop {
        cur.expect_byte(b'{')?;
        cur.skip_ws();
        let mut file = String::new();
        let mut title = String::new();
        let mut subtitle = String::new();
        let mut url = String::new();
        if cur.peek() != Some(b'}') {
            loop {
                let k = cur.parse_string()?;
                cur.expect_byte(b':')?;
                match k.as_str() {
                    "file" | "filename" => file = cur.parse_string()?,
                    "title" | "name" => title = cur.parse_string()?,
                    "subtitle" => subtitle = cur.parse_string()?,
                    "url" => url = cur.parse_string()?,
                    _ => cur.skip_value(1)?,
                }
                cur.skip_ws();
                match cur.peek()? {
                    b',' => cur.pos += 1,
                    b'}' => break,
                    _ => return None,
                }
            }
        }
        cur.expect_byte(b'}')?;
        if !url.is_empty() || !file.is_empty() {
            if url.is_empty() {
                url = format!("/replays/{file}");
            }
            if title.is_empty() {
                title.clone_from(&file);
            }
            out.push(ServerReplayItem {
                file,
                title,
                subtitle,
                url,
            });
        }
        cur.skip_ws();
        match cur.peek()? {
            b',' => cur.pos += 1,
            b']' => {
                cur.pos += 1;
                return Some(out);
            }
            _ => return None,
        }
    }
}

fn parse_replays_json(json: &str) -> Option<Vec<ServerReplayItem>> {
    let mut cur = JsonReader::new(json);
    cur.skip_ws();
    if cur.peek() == Some(b'[') {
        return parse_replays_array(&mut cur);
    }
    cur.expect_byte(b'{')?;
    cur.skip_ws();
    if cur.peek() == Some(b'}') {
        return Some(Vec::new());
    }
    let mut items = Vec::new();
    loop {
        let key = cur.parse_string()?;
        cur.expect_byte(b':')?;
        if matches!(key.as_str(), "replays" | "items" | "entries") {
            items = parse_replays_array(&mut cur)?;
        } else {
            cur.skip_value(1)?;
        }
        cur.skip_ws();
        match cur.peek()? {
            b',' => cur.pos += 1,
            b'}' => return Some(items),
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::painter::{BitmapRgba, GradientStop, LayerKey, PathCmd, SpriteId};
    use crate::touch::JoystickMode;
    use tank_core::{MazeOptions, TtrepReplay};
    use tank_net::{ClientMsg, HostAction, LobbySeat, ServerMsg};

    #[derive(Default)]
    struct TestPainter {
        size: (u32, u32),
        sprites: HashMap<SpriteId, (u32, u32)>,
        layers: HashMap<u8, LayerKey>,
        texts: Vec<String>,
    }

    impl TestPainter {
        fn new(w: u32, h: u32) -> Self {
            Self {
                size: (w, h),
                ..Self::default()
            }
        }
    }

    impl Painter for TestPainter {
        fn size_px(&self) -> (u32, u32) {
            self.size
        }
        fn clear(&mut self, _color: Rgba) {}
        fn save(&mut self) {}
        fn restore(&mut self) {}
        fn set_transform(&mut self, _xf: Affine2d) {}
        fn clip_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32) {}
        fn fill_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32, _color: Rgba) {}
        fn stroke_rect(
            &mut self,
            _x: f32,
            _y: f32,
            _w: f32,
            _h: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn fill_rounded_rect(
            &mut self,
            _x: f32,
            _y: f32,
            _w: f32,
            _h: f32,
            _radius: f32,
            _color: Rgba,
        ) {
        }
        fn stroke_rounded_rect(
            &mut self,
            _x: f32,
            _y: f32,
            _w: f32,
            _h: f32,
            _radius: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn fill_circle(&mut self, _cx: f32, _cy: f32, _r: f32, _color: Rgba) {}
        fn fill_circle_linear_gradient(
            &mut self,
            _cx: f32,
            _cy: f32,
            _r: f32,
            _x0: f32,
            _y0: f32,
            _x1: f32,
            _y1: f32,
            _stops: &[GradientStop],
        ) {
        }
        fn stroke_circle(
            &mut self,
            _cx: f32,
            _cy: f32,
            _r: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn stroke_line(
            &mut self,
            _x0: f32,
            _y0: f32,
            _x1: f32,
            _y1: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn stroke_polyline(
            &mut self,
            _points: &[(f32, f32)],
            _closed: bool,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn fill_polygon(&mut self, _points: &[(f32, f32)], _color: Rgba) {}
        fn fill_path(&mut self, _cmds: &[PathCmd], _color: Rgba) {}
        fn stroke_path(&mut self, _cmds: &[PathCmd], _color: Rgba, _stroke: StrokeStyle) {}
        fn register_sprite(&mut self, id: SpriteId, bitmap: &BitmapRgba) {
            self.sprites.insert(id, (bitmap.width, bitmap.height));
        }
        fn has_sprite(&self, id: SpriteId) -> bool {
            self.sprites.contains_key(&id)
        }
        fn release_sprite(&mut self, id: SpriteId) {
            self.sprites.remove(&id);
        }
        fn draw_sprite(
            &mut self,
            _id: SpriteId,
            _dst_x: f32,
            _dst_y: f32,
            _dst_w: f32,
            _dst_h: f32,
            _alpha: f32,
        ) {
        }
        fn draw_cached_layer(
            &mut self,
            key: LayerKey,
            _dst_x: f32,
            _dst_y: f32,
            build: &mut dyn FnMut(&mut dyn Painter),
        ) {
            if self.layers.get(&key.slot) != Some(&key) {
                self.layers.insert(key.slot, key);
                let mut sub = TestPainter::new(key.width, key.height);
                build(&mut sub);
                self.texts.extend(sub.texts);
            }
        }
        fn measure_text(&mut self, text: &str, size_px: f32, _weight_bold: bool) -> f32 {
            text.chars().count() as f32 * size_px * 0.85
        }
        fn draw_text(&mut self, text: &str, _x: f32, _y: f32, _style: TextStyle) {
            self.texts.push(text.to_owned());
        }
    }

    #[test]
    fn mobile_display_buttons_draw_and_hit_the_same_uncovered_rectangles() {
        let mut app = ClientApp::new(4399, None);
        app.set_active_tab(MenuTab::Settings);
        let mut desktop = TestPainter::new(960, 640);
        app.draw_tab_settings(&mut desktop);
        assert!(!desktop.texts.iter().any(|s| s == "横屏" || s == "全屏"));
        app.set_coarse_pointer_device(true);
        for (w, h) in [(320., 568.), (390., 844.), (844., 390.)] {
            let vp = Viewport::compute(w, h, 2.0, 2.0);
            app.set_safe_area_insets(20., 7., 12., 5.);
            let modal = app.modal_geom(vp);
            let rail = app.rail_geom(vp);
            let mut painter = TestPainter::new(w as u32, h as u32);
            app.draw_tab_settings(&mut painter);
            for ((hit, rect), label) in
                MOBILE_SETTINGS_FOOTER
                    .iter()
                    .zip(["横屏", "全屏", "键位编辑", "返回对局"])
            {
                assert!(painter.texts.iter().any(|s| s == label));
                let r = modal.local_rect_to_css(*rect);
                assert!(
                    r.x >= 5.0
                        && r.y >= 20.0
                        && r.x + r.w < rail.panel_css.x
                        && r.y + r.h <= h - 12.0,
                    "{w}×{h} {label}: {r:?}, rail starts at {}",
                    rail.panel_css.x
                );
                assert!(r.w >= 40.0 && r.h >= 24.0, "{w}×{h} {label}: {r:?}");
                for (x, y) in [
                    (r.x + 1.0, r.y + 1.0),
                    r.center(),
                    (r.x + r.w - 1.0, r.y + r.h - 1.0),
                ] {
                    let (x, y) = modal.css_to_local(x, y);
                    assert_eq!(app.hit_test_modal_local(x, y), Some(*hit));
                }
            }
        }
        app.set_display_host_state(true, true);
        let mut active = TestPainter::new(390, 844);
        app.draw_tab_settings(&mut active);
        assert!(active.texts.iter().any(|s| s == "竖屏"));
        assert!(active.texts.iter().any(|s| s == "退出全屏"));
        assert!(
            !app.force_landscape_active(),
            "native rotation must not rotate touch coordinates twice"
        );
    }

    #[test]
    fn mobile_display_taps_commit_once_on_release_cancel_cleanly_and_work_rotated() {
        let mut app = ClientApp::new(4399, None);
        app.set_active_tab(MenuTab::Settings);
        app.set_menu_open(true);
        app.set_coarse_pointer_device(true);
        for rotated in [false, true] {
            app.set_force_landscape_active(rotated);
            let (w, h) = (390., 844.);
            let vp = if rotated {
                Viewport::compute(h, w, 2., 2.)
            } else {
                Viewport::compute(w, h, 2., 2.)
            };
            for (hit, rect) in MOBILE_SETTINGS_FOOTER[..2].iter().copied() {
                let (x, y) = app.modal_geom(vp).local_rect_to_css(rect).center();
                let (x, y) = if rotated { (w - y, x) } else { (x, y) };
                let count = |app: &mut ClientApp| {
                    app.drain_host_commands()
                        .iter()
                        .filter(|c| {
                            matches!(
                                (hit, c),
                                (UiHit::SettingsLandscape, HostCommand::ToggleMobileLandscape)
                                    | (UiHit::SettingsFullscreen, HostCommand::ToggleFullscreen)
                            )
                        })
                        .count()
                };
                assert!(app.on_touch_pointer_down(71, x, y, w, h, vp));
                assert_eq!(count(&mut app), 0, "down is too early for fullscreen");
                app.on_touch_release_at(99, x, y, w, h, vp);
                assert_eq!(count(&mut app), 0);
                app.on_touch_release_at(71, x, y, w, h, vp);
                app.on_touch_release_at(71, x, y, w, h, vp);
                assert_eq!(count(&mut app), 1);
                for cancel in [false, true] {
                    app.on_touch_pointer_down(72, x, y, w, h, vp);
                    if cancel {
                        app.on_touch_pointer_up(72, true);
                    }
                    app.on_touch_release_at(72, if cancel { x } else { 0. }, y, w, h, vp);
                    assert_eq!(count(&mut app), 0);
                }
            }
        }
        assert!(app.menu_open());
    }

    #[test]
    fn replay_menu_draw_reads_only_page_metadata_and_no_bodies() {
        let mut app = ClientApp::new(4399, None);
        let body: std::sync::Arc<[u8]> = vec![0; 560 * 1024].into();
        for n in 0..(REPLAY_ROWS_PER_PAGE * 3) {
            app.online_recorded_replays.push(MemoryReplayEntry {
                title: format!("clip{n}"), subtitle: "sample".into(), filename: "test.ttrep".into(),
                bytes: body.clone(),
            });
        }
        app.replay_page = 1;
        let mut painter = TestPainter::new(712,490);
        app.draw_tab_replay(&mut painter);
        assert_eq!(app.replay_payload_reads.get(), 0, "no payload access, clone or copy while drawing");
        assert_eq!(painter.texts.iter().filter(|s| s.starts_with("clip")).count(), REPLAY_ROWS_PER_PAGE);
        assert!(std::sync::Arc::ptr_eq(&body, &app.memory_payload(1).unwrap().1));
    }

    #[test]
    fn clicking_a_side_card_picks_a_portrait_unless_the_mouse_is_aiming() {
        let vp = Viewport::compute(1920.0, 1080.0, 1.0, 1.0);
        let mut app = ClientApp::new(4399, None);
        app.select_duel_preset(DuelPreset::LocalTwo);
        app.start_selected_duel();
        app.set_menu_open(false);
        let _ = app.drain_host_commands();
        let layout = crate::render::layout::side_layout(vp, app.active_snapshot()).expect("side columns at 1080p");
        let card = layout.cards.iter().find(|c| c.slot == 1).unwrap().rect;
        let (x, y) = (card.x + card.w * 0.5, card.y + card.h * 0.5);
        app.on_pointer_down(x, y, 0, vp);
        app.on_pointer_up(0);
        let cmds = app.drain_host_commands();
        assert!(cmds.contains(&HostCommand::PickPortrait { key: PortraitKey::Local(1) }), "{cmds:?}");

        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 7];
        app.portrait_picked(PortraitKey::Local(1), jpeg.clone(), 3, 4, vec![90; 48]);
        let cmds = app.drain_host_commands();
        assert!(cmds.iter().any(|c| matches!(c, HostCommand::SavePortrait { seat: 1, bytes } if **bytes == *jpeg)));
        assert!(app.portraits.local_sprites()[1].is_some());
        assert_eq!(app.session.portraits.len(), PORTRAIT_SEATS);
        assert!(app.session.portraits[1].is_some());

        // Mouse aiming in live play: the same click is a shot, not a picker.
        app.session_mut().mouse_mut().set_mode(MouseMode::Classic);
        app.on_pointer_down(x, y, 0, vp);
        app.on_pointer_up(0);
        assert!(!app.drain_host_commands().iter().any(|c| matches!(c, HostCommand::PickPortrait { .. })));
    }

    #[test]
    fn touch_taps_on_side_cards_use_the_drawn_cards_even_over_the_joystick_half() {
        // A phone in landscape: the on-screen controls push the side cards up.
        let vp = Viewport::compute(844.0, 390.0, 3.0, 3.0);
        let mut app = ClientApp::new(4399, None);
        app.select_duel_preset(DuelPreset::LocalTwo);
        app.start_selected_duel();
        app.set_menu_open(false);
        app.set_coarse_pointer_device(true);
        app.touch.set_pinned_visible(true);
        let mut painter = TestPainter::new(844, 390);
        let _ = app.render_frame(&mut painter, vp, Some(16.0));
        let _ = app.drain_host_commands();
        let drawn = crate::render::layout::side_layout(app.last_viewport, app.active_snapshot()).expect("side columns");
        let bare = crate::render::layout::side_layout(vp, app.active_snapshot()).expect("side columns");
        let card = |l: &crate::render::layout::SideLayout, slot| l.cards.iter().find(|c| c.slot == slot).unwrap().rect;
        for slot in [0usize, 1] {
            let (d, b) = (card(&drawn, slot), card(&bare, slot));
            assert!(d.y < b.y, "the controls should move card {slot} up in this layout");
            // Inside the drawn card, above where the card would be without the controls.
            let (x, y) = (d.x + d.w * 0.5, d.y + 2.0);
            assert!(!b.contains(x, y));
            assert_eq!(app.portrait_key_at(x, y, vp), Some(PortraitKey::Local(slot as u8)), "slot {slot}");
            // A finger lifted on the same card opens the picker; the left one must not start
            // the floating joystick, which covers the lower left half of the screen.
            let (x, y) = (d.x + d.w * 0.5, d.y + d.h * 0.6);
            assert!(y >= 390.0 * 0.18);
            let pid = 7 + slot as i32;
            assert!(app.on_touch_pointer_down(pid, x, y, 844.0, 390.0, vp));
            assert!(!app.touch.joystick_active(), "slot {slot}");
            app.on_touch_release_at(pid, x, y, 844.0, 390.0, vp);
            let cmds = app.drain_host_commands();
            assert!(cmds.contains(&HostCommand::PickPortrait { key: PortraitKey::Local(slot as u8) }), "slot {slot}: {cmds:?}");
        }
        // Lifted somewhere else: no picker.
        let d = card(&drawn, 0);
        assert!(app.on_touch_pointer_down(3, d.x + 4.0, d.y + 4.0, 844.0, 390.0, vp));
        app.on_touch_release_at(3, 422.0, 200.0, 844.0, 390.0, vp);
        assert!(!app.drain_host_commands().iter().any(|c| matches!(c, HostCommand::PickPortrait { .. })));
    }

    #[test]
    fn spectators_can_follow_one_team_or_all_of_the_chat() {
        let vp = Viewport::compute(1920.0, 1080.0, 1.0, 1.0);
        let mut app = ClientApp::new(4399, None);
        app.net_client = crate::net_client::tests::spectator_of_2v2_with_chat();
        app.set_menu_open(false);
        let texts = |app: &ClientApp| app.online_said().iter().map(|m| m.text.to_owned()).collect::<Vec<_>>();
        assert_eq!(texts(&app), ["红队进攻", "蓝队防守"]);
        let press_t = |app: &mut ClientApp| {
            assert!(app.on_key_event("KeyT", true));
            app.on_key_event("KeyT", false);
        };
        press_t(&mut app);
        assert_eq!(texts(&app), ["红队进攻"]);
        press_t(&mut app);
        assert_eq!(texts(&app), ["蓝队防守"]);
        press_t(&mut app);
        assert_eq!(texts(&app), ["红队进攻", "蓝队防守"]);

        // The corner log carries the switch for touch screens and stays up while filtered.
        let mut painter = TestPainter::new(1920, 1080);
        let _ = app.render_frame(&mut painter, vp, Some(16.0));
        let panel = app.team_chat_rect.expect("spectator chat log drawn");
        let (x, y) = (panel.x + panel.w * 0.5, panel.y + panel.h * 0.5);
        app.on_pointer_down(x, y, 0, vp);
        app.on_pointer_up(0);
        assert_eq!(texts(&app), ["红队进攻"]);
        let _ = app.render_frame(&mut painter, vp, Some(16.0));
        assert!(app.team_chat_rect.is_some());

        // A seated player never filters, and T is not taken from them.
        let mut player = ClientApp::new(4399, None);
        player.select_duel_preset(DuelPreset::LocalTwo);
        player.start_selected_duel();
        player.set_menu_open(false);
        assert!(player.spectator_chat_teams().is_empty());
        assert!(!player.cycle_chat_team_filter());
    }

    #[test]
    fn animated_portraits_play_and_travel_into_local_replays() {
        use crate::portraits::encode_animated_portrait;
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let mut app = ClientApp::new(4399, None);
        app.select_duel_preset(DuelPreset::LocalTwo);
        app.start_selected_duel();
        let file = encode_animated_portrait(3, 4, &[100, 100], &[0xFF, 0xD8, 0xFF, 0xE0, 3]).unwrap();
        let sheet: Vec<u8> = (0..96).map(|i| i as u8).collect();
        app.portrait_picked(PortraitKey::Local(1), file.clone(), 3, 8, sheet);
        let _ = app.drain_host_commands();
        assert!(app.portraits.is_animated(PortraitKey::Local(1)));
        // The game view gets the next frame when the clock moves on.
        app.portraits.animate(50.0);
        app.sync_local_portraits();
        let a = app.session.portraits[1].clone().unwrap();
        assert!(app.portraits.animate(150.0));
        app.sync_local_portraits();
        let b = app.session.portraits[1].clone().unwrap();
        assert!(!a.same(&b));
        assert!(std::sync::Arc::ptr_eq(&a.texture, &b.texture), "both frames come from one texture");

        // A new frame of the picture is drawn under the cached side cards, so the
        // cards themselves are not rebuilt for it.
        let mut painter = TestPainter::new(1280, 720);
        assert_eq!(app.portraits.held_bytes(), 96);
        let _ = app.render_frame(&mut painter, vp, Some(1.0));
        let before = painter.layers.clone();
        let shown = app.session.portraits[1].clone().unwrap();
        assert!(painter.has_sprite(shown.texture.id));
        assert_eq!(app.portraits.held_bytes(), 0, "the painter holds the pixels now");
        let _ = app.render_frame(&mut painter, vp, Some(100.0));
        assert!(!shown.same(app.session.portraits[1].as_ref().unwrap()));
        assert_eq!(painter.layers, before);

        // A replaced picture's texture is freed by the painter on the next frame.
        app.portrait_picked(PortraitKey::Local(0), vec![0xFF, 0xD8, 0xFF, 0xE0, 8], 3, 4, vec![5; 48]);
        let _ = app.drain_host_commands();
        let _ = app.render_frame(&mut painter, vp, Some(16.0));
        let old = app.session.portraits[0].clone().unwrap();
        assert!(painter.has_sprite(old.texture.id));
        app.portrait_picked(PortraitKey::Local(0), vec![0xFF, 0xD8, 0xFF, 0xE0, 9], 3, 4, vec![6; 48]);
        let _ = app.drain_host_commands();
        let _ = app.render_frame(&mut painter, vp, Some(16.0));
        assert!(!painter.has_sprite(old.texture.id));
        assert!(app.portraits.clear(PortraitKey::Local(0)));
        app.sync_local_portraits();

        // A painter that does not have the texture any more gets it decoded again.
        let mut fresh = TestPainter::new(1280, 720);
        let _ = app.render_frame(&mut fresh, vp, Some(16.0));
        let _ = app.render_frame(&mut fresh, vp, Some(16.0));
        let cmds = app.drain_host_commands();
        assert!(cmds.iter().any(|c| matches!(c, HostCommand::DecodePortrait { key: PortraitKey::Local(1), .. })), "{cmds:?}");

        // A replay of this game keeps the file, and watching it decodes the picture again.
        app.session.step_ticks_exact(40, vp);
        let sealed = app.session.seal_recorder_entry(1).unwrap();
        let replay = tank_core::TtrepReplay::decode(&sealed.bytes).unwrap();
        assert_eq!(replay.portraits, [(1, file.clone())]);
        app.load_replay_bytes("t", &sealed.bytes).unwrap();
        let cmds = app.drain_host_commands();
        assert!(cmds.iter().any(|c| matches!(c, HostCommand::DecodePortrait { key: PortraitKey::Replay(1), .. })), "{cmds:?}");
        assert_eq!(app.portraits.bytes(PortraitKey::Replay(1)), Some(&file[..]));
        app.exit_replay_if_any();
        assert!(app.portraits.bytes(PortraitKey::Replay(1)).is_none());
    }

    #[test]
    fn flash_layout_seed137_compact_button_opens_but_last_column_fires() {
        let vp = Viewport::compute(712.0, 490.0, 1.0, 1.0);
        let mut app = ClientApp::new(137, None);
        app.select_duel_preset(DuelPreset::LocalTwo);
        app.start_selected_duel();
        assert_eq!(app.active_snapshot().dimensions(), (11, 4));
        let rail = app.rail_geom(vp);
        assert!(rail.compact);
        let (x,y) = rail.panel_css.center();
        app.on_pointer_down(x, y, 0, vp);
        app.on_pointer_up(0);
        assert!(app.menu_open());
        assert!(!app.rail_geom(vp).compact);
        app.set_menu_open(false);
        app.session_mut().mouse_mut().set_mode(MouseMode::Classic);
        let (right, _) = crate::render::arena_css_edges(app.active_snapshot(), vp);
        app.on_pointer_move(right - 20.0, 102.0, true, vp);
        assert_eq!(app.desired_cursor(), PointerCursor::Hidden);
        app.on_pointer_down(right - 20.0, 102.0, 0, vp);
        app.on_pointer_up(0);
        app.session_mut().step_ticks_exact(1, vp);
        assert!(!app.menu_open() && !app.session().snapshot().bullets().is_empty());

        // In a portrait window CSS-rotated +90°, real pointer coordinates must hit the
        // same compact toggle. The old invisible column is still outside its hit rect.
        app.touch.set_force_landscape_active(true);
        let (x, y) = app.rail_geom(vp).panel_css.center();
        assert!(app.on_touch_pointer_down(71, 490.0-y, x, 490.0, 712.0, vp));
        assert!(app.menu_open());
        app.on_touch_pointer_up(71, false);
    }

    #[test]
    fn flash_layout_fits_rail_to_actual_maze_and_never_steals_the_last_column() {
        use tank_core::{Battle, BattleSettings, Cell, Maze, TankPose};
        for (cols, rows, screen, compact) in [
            (11, 4, (712.0, 490.0), true),
            (11, 4, (800.0, 600.0), true),
            (11, 4, (1600.0, 800.0), false),
            (8, 8, (712.0, 490.0), false),
            (4, 11, (712.0, 490.0), false),
        ] {
            let m = Maze::from_passages(cols, rows, &[]).unwrap();
            let spawn = [Cell::new(0, 0), Cell::new(cols - 1, rows - 1)]
                .map(|c| TankPose::new(m.cell_center(c).unwrap(), 0.0));
            let snap = Battle::new(m, BattleSettings::default(), &spawn).unwrap().snapshot();
            for dpr in [1.0, 1.25, 2.0, 3.0] {
                let vp = Viewport::compute(screen.0, screen.1, dpr, dpr).classic();
                let mut rail = RailGeometry::compute(vp);
                rail.fit_battle(vp, SafeAreaInsets::default(), &snap);
                assert_eq!(compact, rail.compact, "{cols}×{rows} {screen:?}");
                let (right, bottom) = crate::render::arena_css_edges(&snap, vp);
                if compact {
                    assert!(rail.panel_css.y > bottom + 0.5);
                    let (x, y) = rail.panel_css.center();
                    assert_eq!(rail.hit_test(x, y), Some(RailButton::ToggleMenu));
                } else {
                    assert!(rail.panel_css.x > right);
                }
                for y in 0..bottom.floor() as i32 {
                    assert!(!rail.panel_css.contains(right - 1.0, y as f32));
                    assert_eq!(rail.hit_test(right - 1.0, y as f32), None);
                }
            }
        }
    }

    #[test]
    fn menu_defaults_open_and_enter_or_modal_button_starts_1v1_match() {
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let mut app = ClientApp::new(0x4399, None);
        assert!(app.menu_open());
        assert_eq!(app.active_tab(), MenuTab::Duel);
        assert_eq!(app.active_mode_name(), "local");
        assert!(app.session().menu_paused());

        // Digit keys 1..4 switch tabs while menu is open.
        assert!(app.on_key_event("Digit3", true));
        assert!(app.on_key_event("Digit3", false));
        assert_eq!(app.active_tab(), MenuTab::Settings);
        assert!(app.on_key_event("Digit1", true));
        assert!(app.on_key_event("Digit1", false));
        assert_eq!(app.active_tab(), MenuTab::Duel);

        // Pressing Enter starts the 1v1 match and closes the modal.
        assert!(app.on_key_event("Enter", true));
        assert!(app.on_key_event("Enter", false));
        assert!(!app.menu_open());
        assert!(!app.session().menu_paused());
        assert_eq!(app.session().setup().preset, DuelPreset::VsLaika);

        // Reopen menu, select LocalTwo + brawl + large maze, and click "开始对局 (Enter)" button.
        app.set_menu_open(true);
        app.select_duel_preset(DuelPreset::LocalTwo);
        app.set_pending_brawl(true);
        app.set_pending_large_maze(true);

        let modal = ModalGeometry::compute(vp);
        let (lx, ly) = DUEL_START_RECT.center();
        let click_x = modal.card_css.x + lx * modal.scale;
        let click_y = modal.card_css.y + ly * modal.scale;
        app.on_pointer_down(click_x, click_y, 0, vp);
        app.on_pointer_up(0);

        assert!(!app.menu_open());
        assert_eq!(app.session().setup().preset, DuelPreset::LocalTwo);
        assert!(app.session().brawl_enabled());
        assert!(app.session().setup().large_maze);
    }

    #[test]
    fn right_rail_buttons_hit_accurately_and_never_leak_mouse_shots() {
        // This test exercises an expanded rail (classic stage). A narrow viewport is covered separately.
        let vp = Viewport::compute(1920.0, 960.0, 1.0, 1.0).classic();
        let mut app = ClientApp::new(0x4399, None);
        app.start_selected_duel();
        assert!(!app.menu_open());

        app.session_mut().mouse_mut().set_mode(MouseMode::Classic);

        let rail = app.rail_geom(vp);
        assert!(!rail.compact);
        let click_rail = |app: &mut ClientApp, index: usize| {
            let (_, rect) = rail.buttons_css[index];
            let (cx, cy) = rect.center();
            app.on_pointer_move(cx, cy, true, vp);
            assert_eq!(app.desired_cursor(), PointerCursor::Pointer);
            app.on_pointer_down(cx, cy, 0, vp);
            app.on_pointer_up(0);
        };

        // Button 3: Toggle Brawl
        assert!(!app.session().brawl_enabled());
        click_rail(&mut app, 3);
        assert!(app.session().brawl_enabled());
        app.session_mut().step_ticks_exact(1, vp);
        assert!(
            app.session().snapshot().bullets().is_empty(),
            "clicking right rail brawl button must never fire a mouse shot"
        );

        // Button 5: Cycle Mouse Mode (Classic -> New -> Off -> Classic)
        click_rail(&mut app, 5);
        assert_eq!(app.session().mouse().mode(), MouseMode::New);
        click_rail(&mut app, 5);
        assert_eq!(app.session().mouse().mode(), MouseMode::Off);
        click_rail(&mut app, 5);
        assert_eq!(app.session().mouse().mode(), MouseMode::Classic);
        app.session_mut().step_ticks_exact(1, vp);
        assert!(app.session().snapshot().bullets().is_empty());

        // Button 2: Restart Round
        let round_before = app.session().snapshot().round_number();
        click_rail(&mut app, 2);
        assert_eq!(app.session().snapshot().round_number(), round_before + 1);
        app.session_mut().step_ticks_exact(1, vp);
        assert!(app.session().snapshot().bullets().is_empty());

        // Button 0: Open & Close Menu
        click_rail(&mut app, 0);
        assert!(app.menu_open());
        click_rail(&mut app, 0);
        assert!(!app.menu_open());

        app.on_pointer_move(420.0, 300.0, true, vp);
        assert_eq!(app.desired_cursor(), PointerCursor::Hidden);
    }

    #[test]
    fn escape_menu_toggle_latches_held_keys_with_zero_ghost_movement() {
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let mut app = ClientApp::new(0x4399_7777, None);
        app.select_duel_preset(DuelPreset::LocalTwo);
        app.start_selected_duel();

        let p0_initial = app.session().snapshot().tanks()[0].pose;

        assert!(app.on_key_event("KeyA", true));
        app.session_mut().step_ticks_exact(2, vp);
        let p0_turned = app.session().snapshot().tanks()[0].pose;
        assert_ne!(p0_turned.angle_deg, p0_initial.angle_deg);

        assert!(app.on_key_event("Escape", true));
        assert!(app.on_key_event("Escape", false));
        assert!(app.menu_open());

        assert!(app.on_key_event("Escape", true));
        assert!(app.on_key_event("Escape", false));
        assert!(!app.menu_open());

        assert!(app.on_key_event("KeyA", true));
        app.session_mut().step_ticks_exact(4, vp);
        let p0_after_resume = app.session().snapshot().tanks()[0].pose;
        assert_eq!(
            p0_after_resume, p0_turned,
            "held movement key across Esc open/close must stay blocked until physically released"
        );

        assert!(app.on_key_event("KeyA", false));
        assert!(app.on_key_event("KeyA", true));
        app.session_mut().step_ticks_exact(2, vp);
        assert_ne!(
            app.session().snapshot().tanks()[0].pose.angle_deg,
            p0_after_resume.angle_deg
        );
    }

    #[test]
    fn render_frame_covers_all_tabs_and_never_renders_trail_switches() {
        let vp = Viewport::compute(1384.0, 960.0, 1.0, 1.0);
        let mut painter = TestPainter::new(1384, 960);
        let mut app = ClientApp::new(0x4399, None);

        for tab in MenuTab::ALL {
            app.set_active_tab(tab);
            let _ = app.render_frame(&mut painter, vp, None);
        }
        assert!(painter.texts.iter().any(|t| t == "开始对局 (Enter)"));
        assert!(painter.texts.iter().any(|t| t == "鼠标瞄准模式"));
        // Strictly verify zero spectator trail UI strings exist anywhere in the 4 tabs!
        assert!(
            !painter
                .texts
                .iter()
                .any(|t| t.contains("尾迹") || t.contains("轨迹")),
            "spectator trails must NEVER appear anywhere in the UI"
        );

        app.start_selected_duel();
        if app.session().show_nameplates() {
            app.session_mut().toggle_show_nameplates();
        }
        painter.texts.clear();
        let _ = app.render_frame(&mut painter, vp.classic(), Some(16.0));
        assert!(painter.texts.iter().any(|t| t == "重开 (R)"));

        // Battle presentation: player columns, round header, and the menu folded into one button.
        painter.texts.clear();
        let _ = app.render_frame(&mut painter, vp, Some(16.0));
        assert!(painter.texts.iter().any(|t| t.starts_with("第 ") && t.contains(" 局")));
        assert!(painter.texts.iter().any(|t| t == "菜单/快捷"));
        assert!(!painter.texts.iter().any(|t| t == "重开 (R)"));
    }

    #[test]
    fn elite_and_community_bots_auto_emit_ws_connect_and_drive_t05_auto_room_plan() {
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let mut app = ClientApp::new(0x4399_1234, None);
        app.set_default_ws_url("ws://127.0.0.1:18080");
        app.set_bot_catalog_json(
            r#"{"bots":[
                {"kind":0,"id":"laika","name":"Laika","title":"原版 4399 AI","available":true},
                {"kind":1,"id":"master","name":"Master4399","title":"全武器大师","available":true},
                {"kind":10,"id":"omega","name":"OmegaBot","title":"社区冠军","available":true}
            ]}"#,
        );

        // Click the Tab 1 AI opponent selector once (`Laika(0) -> Master4399(1)`) and start match.
        let modal = ModalGeometry::compute(vp);
        let click_modal = |app: &mut ClientApp, rect: UiRect| {
            let (lx, ly) = rect.center();
            app.on_pointer_down(
                modal.card_css.x + lx * modal.scale,
                modal.card_css.y + ly * modal.scale,
                0,
                vp,
            );
            app.on_pointer_up(0);
        };

        click_modal(&mut app, DUEL_AI_SELECTOR_RECT);
        assert_eq!(app.duel_ai_kind, 1);
        click_modal(&mut app, DUEL_START_RECT);

        assert_eq!(app.active_mode_name(), "online_lobby");
        let cmds = app.drain_host_commands();
        assert!(
            cmds.contains(&HostCommand::WsConnect {
                ws_url: "ws://127.0.0.1:18080".to_owned()
            }),
            "starting against Master4399 (bot_kind=1) must emit HostCommand::WsConnect"
        );

        // Simulate WS open -> JoinRoom, then Welcome -> SetConfig + AddBot(1)!
        app.on_ws_open();
        let open_cmds = app.drain_host_commands();
        let join_bin = open_cmds
            .iter()
            .find_map(|c| match c {
                HostCommand::WsSendBinary(b) => Some(b.as_slice()),
                _ => None,
            })
            .expect("JoinRoom frame");
        match ClientMsg::decode(join_bin).expect("decode JoinRoom") {
            ClientMsg::JoinRoom { room_id, role, .. } => {
                assert!(room_id.starts_with("ai_"));
                assert_eq!(role, SeatRole::Human);
            }
            other => panic!("expected JoinRoom, got {other:?}"),
        }

        let welcome = ServerMsg::Welcome {
            client_id: 1,
            reconnect_token: 42,
            your_slot: Some(0),
            is_host: true,
            room_id: "ai_10000".to_owned(),
            config: RoomConfig {
                max_tanks: 2,
                ..RoomConfig::default()
            },
            seats: vec![
                LobbySeat {
                    slot: 0,
                    occupied: true,
                    connected: true,
                    role: SeatRole::Human,
                    ready: false,
                    name: "玩家1".to_owned(),
                    team: None,
                },
                LobbySeat {
                    slot: 1,
                    occupied: false,
                    connected: false,
                    role: SeatRole::Human,
                    ready: false,
                    name: String::new(),
                    team: None,
                },
            ],
        };
        app.on_ws_binary(&welcome.encode(), 1200.0);
        let post_welcome = app.drain_host_commands();
        let decoded_actions: Vec<ClientMsg> = post_welcome
            .iter()
            .filter_map(|c| match c {
                HostCommand::WsSendBinary(b) => ClientMsg::decode(b).ok(),
                _ => None,
            })
            .collect();
        assert!(
            decoded_actions.iter().any(|m| matches!(
                m,
                ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 1 })
            )),
            "T0.5 AutoRoomPlan must request AddBot {{ bot_kind: 1 }} after host Welcome"
        );
    }

    #[test]
    fn preferences_json_round_trips_all_settings_and_touch_layout_losslessly() {
        let mut src = ClientApp::new(0x4399, None);
        src.session_mut().set_max_bullets(8);
        src.session_mut().set_crate_max(5);
        src.session_mut().set_crate_interval_mult(0.5);
        src.session_mut().set_use_smooth_collision(false);
        src.set_pending_brawl(true);
        src.set_pending_large_maze(true);
        src.session_mut().mouse_mut().set_mode(MouseMode::New);
        src.session_mut().set_pacing(FramePacing::Hz120);
        src.set_all_label_modes(LabelMode::CompactNameOnly);
        src.session_mut().set_audio_muted(true);
        src.audio_volume = 0.40;
        src.session_mut().set_use_skin(false);
        src.session_mut().set_show_probes(true);
        src.touch.set_pinned_visible(true);
        src.touch.config_mut().mode = JoystickMode::Heading;
        src.touch.config_mut().floating_joystick = false;
        src.touch.config_mut().landscape.joy_x_pct = 21.5;
        src.touch.config_mut().landscape.fire_scale = 1.25;
        src.online_player_name = "四三九九高手".to_owned();
        src.selected_skin_id = "neon_pack".to_owned();
        src.selected_sound_id = "arcade_sfx".to_owned();

        let exported = src.export_preferences_json();
        assert!(exported.starts_with('{') && exported.ends_with('}'));

        let mut dst = ClientApp::new(0x9999, None);
        dst.apply_preferences_json(&exported);

        assert_eq!(dst.session().max_bullets(), 8);
        assert_eq!(dst.session().crate_max(), 5);
        assert!((dst.session().crate_interval_mult() - 0.5).abs() < 1e-6);
        assert!(!dst.session().use_smooth_collision());
        assert_eq!(dst.pending_mode,tank_core::MatchMode::Brawl);
        assert!(dst.pending_large_maze);
        assert_eq!(dst.session().mouse().mode(), MouseMode::New);
        assert_eq!(dst.session().pacing(), FramePacing::Hz120);
        assert_eq!(dst.session().label_mode(), LabelMode::CompactNameOnly);
        assert!(dst.session().audio_muted());
        assert!((dst.audio_volume - 0.40).abs() < 1e-5);
        assert!(!dst.session().use_skin());
        assert!(dst.session().show_probes());
        assert!(dst.touch.pinned_visible());
        assert_eq!(dst.touch.config(), src.touch.config());
        assert_eq!(dst.online_player_name, "四三九九高手");
        assert_eq!(dst.selected_skin_id, "neon_pack");
        assert_eq!(dst.selected_sound_id, "arcade_sfx");
        assert_eq!(dst.export_preferences_json(), exported);
    }

    #[test]
    fn ime_text_field_focus_returns_exact_css_box_and_shields_all_game_shortcuts() {
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let mut app = ClientApp::new(0x4399, None);
        app.apply_url_online_params(true, Some("ws://10.0.0.2:18080"), Some("arena8"), None);
        assert!(app.menu_open());
        assert_eq!(app.active_tab(), MenuTab::Multi);
        assert!(!app.has_active_text_field());

        // Click Nickname input field (`field_id = 3`).
        let modal = ModalGeometry::compute(vp);
        let nick_css = modal.local_rect_to_css(LOBBY_FIELD_NAME_RECT);
        let (cx, cy) = nick_css.center();
        app.on_pointer_down(cx, cy, 0, vp);
        app.on_pointer_up(0);

        assert!(app.has_active_text_field());
        let spec = app.ime_focus_spec(vp).expect("focused field spec");
        assert_eq!(spec.field_id, FIELD_ID_NICKNAME);
        assert!((spec.css_x - nick_css.x).abs() < 1e-3);
        assert!((spec.css_y - nick_css.y).abs() < 1e-3);
        assert!((spec.css_w - nick_css.w).abs() < 1e-3);
        assert!((spec.css_h - nick_css.h).abs() < 1e-3);

        // While focused, game/tab shortcuts (`Digit1`, `KeyR`, `KeyU`, `KeyL`, `Space`) must be shielded!
        let muted_before = app.session().audio_muted();
        let label_before = app.session().label_mode();
        for code in ["Digit1", "KeyR", "KeyU", "KeyL", "KeyB", "Space"] {
            assert!(
                !app.on_key_event(code, true),
                "key {code} must return false so HTML input receives keystrokes natively"
            );
            assert!(!app.on_key_event(code, false));
        }
        assert_eq!(app.active_tab(), MenuTab::Multi);
        assert_eq!(app.session().audio_muted(), muted_before);
        assert_eq!(app.session().label_mode(), label_before);

        // Update CJK text via IME callback and commit with Enter.
        app.on_ime_text_changed(FIELD_ID_NICKNAME, "坦克王", true);
        // During CJK composition, even Enter is passed through to IME (`false`).
        assert!(!app.on_key_event("Enter", true));
        app.on_ime_text_changed(FIELD_ID_NICKNAME, "坦克王", false);
        assert!(app.on_key_event("Enter", true));
        assert!(app.on_key_event("Enter", false));

        assert!(!app.has_active_text_field());
        assert_eq!(app.online_player_name, "坦克王");
        // Now Digit1 switches tabs normally again!
        assert!(app.on_key_event("Digit1", true));
        assert!(app.on_key_event("Digit1", false));
        assert_eq!(app.active_tab(), MenuTab::Duel);
    }

    #[test]
    fn loading_a_second_replay_of_the_same_shape_shows_its_own_messages() {
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let make = |text: &str| {
            TtrepReplay {
                seed: 0x4399_5555,
                tank_count: 2,
                fixed_maze: Some(MazeOptions { width: 6, height: 4, open_dead_ends: false }),
                max_bullets: 5,
                use_smooth_collision: true,
                crate_max: 3,
                crate_interval_mult: 1.0,
                names: vec!["红方".to_owned(), "蓝方".to_owned()],
                total_ticks: 40,
                inputs: vec![0; 80],
                initial_state: None,
                tick_actions: vec![tank_core::ReplayTickAction {
                    tick: 0,
                    kind: tank_core::ReplayActionKind::TeamSay { slot: 0, text: text.to_owned() },
                }],
                portraits: Vec::new(),
                round: None,
            }
            .encode()
            .expect("encode ttrep")
        };
        let mut app = ClientApp::new(0x4399, None);
        let mut painter = TestPainter::new(1280, 720);
        for text in ["第一份", "第二份"] {
            app.load_replay_bytes("t", &make(text)).expect("load replay");
            let _ = app.render_frame(&mut painter, vp, Some(16.0));
            let said: Vec<_> = app.replay_feed.said().map(|m| m.text.to_owned()).collect();
            assert_eq!(said, [text]);
        }
    }

    #[test]
    fn load_replay_bytes_enters_replay_mode_and_supports_g_takeover_and_backspace_restore() {
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        // Build a valid 40-tick 2-tank `.ttrep` v2 replay.
        let rep = TtrepReplay {
            seed: 0x4399_5555,
            tank_count: 2,
            fixed_maze: Some(MazeOptions {
                width: 6,
                height: 4,
                open_dead_ends: false,
            }),
            max_bullets: 5,
            use_smooth_collision: true,
            crate_max: 3,
            crate_interval_mult: 1.0,
            names: vec!["红方".to_owned(), "蓝方".to_owned()],
            total_ticks: 40,
            inputs: vec![0b0_0001; 80],
            initial_state: None,
            tick_actions: Vec::new(),
            round: None,
            portraits: Vec::new(),
        };
        let bytes = rep.encode().expect("encode ttrep");

        let mut app = ClientApp::new(0x4399, None);
        app.load_replay_bytes("测试回放", &bytes)
            .expect("load replay bytes");
        assert!(!app.menu_open());
        assert_eq!(app.active_mode_name(), "replay");
        assert_eq!(app.replay_tick_summary(), Some((0, 40, false)));

        // Advance 10 ticks (400 ms) of normal playback.
        let mut painter = TestPainter::new(1280, 720);
        for _ in 0..10 {
            let _ = app.render_frame(&mut painter, vp, Some(40.0));
        }
        assert_eq!(app.replay_tick_summary(), Some((10, 40, false)));
        let origin_state_bytes = app
            .replay_player
            .as_ref()
            .unwrap()
            .battle()
            .to_state_bytes();

        // Press `G` to take over slot 0 and steer left + fire for 6 ticks.
        assert!(app.on_key_event("KeyG", true));
        assert!(app.on_key_event("KeyG", false));
        assert_eq!(app.replay_tick_summary(), Some((10, 40, true)));

        assert!(app.on_key_event("KeyA", true));
        assert!(app.on_key_event("Space", true));
        for _ in 0..6 {
            let _ = app.render_frame(&mut painter, vp, Some(40.0));
        }
        assert!(app.on_key_event("KeyA", false));
        assert!(app.on_key_event("Space", false));
        assert_ne!(
            app.replay_player.as_ref().unwrap().battle().to_state_bytes(),
            origin_state_bytes,
            "live Endgame Takeover must diverge from original replay timeline"
        );

        // Press `Backspace` to exit takeover and verify 100% bit-exact restoration to tick 10!
        assert!(app.on_key_event("Backspace", true));
        assert!(app.on_key_event("Backspace", false));
        assert_eq!(app.replay_tick_summary(), Some((10, 40, false)));
        assert_eq!(
            app.replay_player.as_ref().unwrap().battle().to_state_bytes(),
            origin_state_bytes,
            "Backspace must restore Battle state at takeover_origin_tick bit-for-bit"
        );
    }

    #[test]
    fn blur_and_refocus_never_locks_out_wasd_or_space_gameplay_keys() {
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let mut app = ClientApp::new(0x4399_9999, None);
        app.start_selected_duel();
        assert!(!app.menu_open());

        // Simulate browser tab blur (e.g. Alt-Tab / webview focus change).
        app.on_blur_or_hidden();

        let initial_pose = app.active_snapshot().tanks()[0].pose;
        let initial_bullets = app.active_snapshot().tanks()[0].live_bullets;

        // Immediately press KeyW + KeyD + Space without needing a separate focus event first.
        assert!(app.on_key_event("KeyW", true));
        assert!(app.on_key_event("KeyD", true));
        assert!(app.on_key_event("Space", true));
        assert!(app.on_key_event("Space", false));

        let mut painter = TestPainter::new(1280, 720);
        // Step tick 1 immediately to observe the freshly spawned bullet before any near-wall bounce self-kill.
        let _ = app.render_frame(&mut painter, vp, Some(40.0));
        let cues_tick1 = app.drain_sound_cues();
        let fired_tick1 = app.active_snapshot().tanks()[0].live_bullets > initial_bullets
            || !app.active_snapshot().bullets().is_empty()
            || !cues_tick1.is_empty();
        assert!(
            fired_tick1,
            "P1 tank must fire on Space after window blur"
        );

        for _ in 0..4 {
            let _ = app.render_frame(&mut painter, vp, Some(40.0));
        }

        let after_tank = &app.active_snapshot().tanks()[0];
        let moved_dist = (after_tank.pose.position.x - initial_pose.position.x)
            .hypot(after_tank.pose.position.y - initial_pose.position.y);
        let turned = (after_tank.pose.angle_deg - initial_pose.angle_deg).abs();
        assert!(
            moved_dist > 1.0 || turned > 1.0,
            "P1 tank must respond to KeyW/KeyD after window blur, got dist={moved_dist}, turned={turned}"
        );
    }

    #[test]
    fn online_in_match_flushes_neutral_zero_input_on_escape_menu_blur_touch_editor_and_ime_focus() {
        use tank_net::MatchStartInfo;

        let vp = Viewport::compute(1280.0, 720.0, 1.0, 1.0);
        let mut painter = TestPainter::new(1280, 720);
        let mut app = ClientApp::new(0x4399_A1A1, None);

        // Exercise saved-session lobby defaults & token seeding (`A5`).
        app.apply_saved_session_lobby_defaults(
            "  ws://127.0.0.1:18080/ws  ",
            "  arena_a1  ",
            "  车长A1  ",
        );
        assert!(app.menu_open());
        app.connect_manual_lobby();
        assert_eq!(
            app.online_connection_target(),
            ("ws://127.0.0.1:18080/ws", "arena_a1", SeatRole::Human)
        );
        assert!(app.seed_reconnect_token_if_matching(
            "ws://127.0.0.1:18080/ws",
            "arena_a1",
            SeatRole::Human,
            0xCAFE_1234,
        ));
        assert_eq!(
            app.active_reconnect_session(),
            Some((
                "ws://127.0.0.1:18080/ws",
                "arena_a1",
                "车长A1",
                SeatRole::Human,
                0xCAFE_1234,
            ))
        );
        let _ = app.drain_host_commands();

        // Enter `InMatch` as slot 0 human.
        let cfg = RoomConfig::default();
        let start = ServerMsg::MatchStart(MatchStartInfo {
            seed: 0x4399,
            tank_count: 2,
            fixed_maze: None,
            options: cfg.to_battle_options(),
            seat_names: vec!["车长A1".to_owned(), "Laika".to_owned()],
            your_slot: Some(0),
            mode: tank_core::MatchMode::Classic, brawl_mode: false,
            spread_spawns: false,
            team_2v2: false,
        });
        app.on_ws_binary(&start.encode(), 1000.0);
        assert!(!app.menu_open());
        assert_eq!(app.active_mode_name(), "online_match");
        let _ = app.drain_host_commands();

        let extract_input_bytes = |cmds: &[HostCommand]| -> Vec<u8> {
            cmds.iter()
                .filter_map(|cmd| match cmd {
                    HostCommand::WsSendBinary(raw) => match tank_net::decode_client_msg_ext(raw).ok()?.0 {
                        ClientMsg::InputTick { input_byte, .. } => Some(input_byte),
                        ClientMsg::ResetHumanInput { .. } => Some(0x80),
                        _ => None,
                    },
                    _ => None,
                })
                .collect()
        };

        // 1. Hold KeyW + Space and step one 40ms frame -> emits non-zero movement + fire packet.
        assert!(app.on_key_event("KeyW", true));
        assert!(app.on_key_event("Space", true));
        let _ = app.render_frame(&mut painter, vp, Some(40.0));
        let non_zero_inputs = extract_input_bytes(&app.drain_host_commands());
        assert!(
            non_zero_inputs.iter().any(|&b| (1..=31).contains(&b)),
            "expected non-zero PlayerInput/InputTick before suspending controls, got {non_zero_inputs:?}"
        );

        // 2. Press Escape (`set_menu_open(true)`) -> immediately queues neutral `input_byte == 0`!
        assert!(app.on_key_event("Escape", true));
        assert!(app.on_key_event("Escape", false));
        assert!(app.menu_open());
        let esc_inputs = extract_input_bytes(&app.drain_host_commands());
        assert_eq!(
            esc_inputs,
            vec![0x80],
            "Escape menu open must immediately flush InputTick {{ input_byte: 0 }}"
        );

        // Close menu, re-press KeyD, step 40ms -> non-zero input again.
        app.set_menu_open(false);
        let _ = app.drain_host_commands();
        assert!(app.on_key_event("KeyW", false));
        assert!(app.on_key_event("Space", false));
        assert!(app.on_key_event("KeyD", true));
        let _ = app.render_frame(&mut painter, vp, Some(40.0));
        assert!(extract_input_bytes(&app.drain_host_commands())
            .iter()
            .any(|&b| (1..=31).contains(&b)));

        // 3. Window blur / visibility hidden (`on_blur_or_hidden()`) -> immediately queues `input_byte == 0`!
        app.on_blur_or_hidden();
        let blur_inputs = extract_input_bytes(&app.drain_host_commands());
        assert_eq!(
            blur_inputs,
            vec![0x80],
            "on_blur_or_hidden must immediately flush InputTick {{ input_byte: 0 }}"
        );

        // 4. Opening touch layout editor AND focusing an IME field while InMatch also flush `input_byte == 0`!
        assert!(app.on_key_event("KeyA", true));
        let _ = app.render_frame(&mut painter, vp, Some(40.0));
        assert!(extract_input_bytes(&app.drain_host_commands())
            .iter()
            .any(|&b| (1..=31).contains(&b)));
        app.open_touch_editor_preview();
        assert_eq!(extract_input_bytes(&app.drain_host_commands()), vec![0x80]);

        app.touch.set_editor_open(false);
        app.focus_ime_field(FIELD_ID_NICKNAME);
        assert_eq!(extract_input_bytes(&app.drain_host_commands()), vec![0x80]);
    }
}
