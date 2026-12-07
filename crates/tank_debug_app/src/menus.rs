//! Pure-4399 Light Arcade 桌面端悬浮菜单（4 标签页）与常驻右侧快捷栏。
//! 弹窗与右侧栏采用窗口像素空间自适应绘制，绝不挤压居中战场画布。

use std::collections::HashMap;
use std::env;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use tank_core::crate_pickup::{CRATESPAWNMAZESIZESCALE, CRATESPAWNTIMEBASE, CRATESPAWNTIMERANDOM};
use tank_core::{
    Battle, BattleError, BattleSettings, CrateSettings, EquipmentKind, GameRng, MazeOptions, Point,
    RenderSnapshot, SplitMix64, TankId, WeaponKind,
};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path as SkiaPath, PathBuilder, Pixmap, Rect, Stroke,
    Transform,
};
use ttf_parser::{Face, OutlineBuilder};

const SPECIALS: [WeaponKind; 7] = [
    WeaponKind::Laser,
    WeaponKind::Frag,
    WeaponKind::Gatling,
    WeaponKind::Homing,
    WeaponKind::DeathRay,
    WeaponKind::Mine,
    WeaponKind::RcMissile,
];

/// 4399 桌面端内置 5 位 AI 对手（与网页端完全对齐）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BotKind {
    #[default]
    Laika,
    Master4399,
    Sniper,
    Rusher,
    Trapper,
}

impl BotKind {
    pub const ALL: [Self; 5] = [
        Self::Laika,
        Self::Master4399,
        Self::Sniper,
        Self::Rusher,
        Self::Trapper,
    ];

    pub const fn next(self) -> Self {
        match self {
            Self::Laika => Self::Master4399,
            Self::Master4399 => Self::Sniper,
            Self::Sniper => Self::Rusher,
            Self::Rusher => Self::Trapper,
            Self::Trapper => Self::Laika,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Laika => "Laika",
            Self::Master4399 => "Master4399",
            Self::Sniper => "Sniper",
            Self::Rusher => "Rusher",
            Self::Trapper => "Trapper",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Laika => "Laika",
            Self::Master4399 => "Master",
            Self::Sniper => "Sniper",
            Self::Rusher => "Rusher",
            Self::Trapper => "Trapper",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Laika => "原版 4399 AI",
            Self::Master4399 => "全武器大师 · S级",
            Self::Sniper => "折射狙击手",
            Self::Rusher => "狂暴突击手",
            Self::Trapper => "诡雷控场师",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::Laika => "本地秒开",
            Self::Master4399 => "S 级",
            Self::Sniper => "狙击",
            Self::Rusher => "突击",
            Self::Trapper => "控场",
        }
    }

    pub const fn desc_lines(self) -> (&'static str, &'static str) {
        match self {
            Self::Laika => ("经典官方内置 Rust AI", "零延迟秒开，原汁原味手感"),
            Self::Master4399 => ("精通激光折射与死光预判", "高阶走位闪避的全能大师"),
            Self::Sniper => ("擅长卡角反弹与远距狙击", "精准穿墙预测敌方走位"),
            Self::Rusher => ("高速贴脸压迫与积极抢箱", "近距压制节奏极快的突击手"),
            Self::Trapper => ("擅长关键通道布雷与控场", "利用道具反手围堵限制走位"),
        }
    }

    pub const fn script_rel_path(self) -> Option<&'static str> {
        match self {
            Self::Laika => None,
            Self::Master4399 => Some("bots/master_4399_bot.py"),
            Self::Sniper => Some("bots/sniper_4399_bot.py"),
            Self::Rusher => Some("bots/rusher_4399_bot.py"),
            Self::Trapper => Some("bots/trapper_4399_bot.py"),
        }
    }

    pub const fn accent_color(self) -> u32 {
        match self {
            Self::Laika => 0x262626,
            Self::Master4399 => 0xE61919,
            Self::Sniper => 0x1A53FF,
            Self::Rusher => 0xE66A00,
            Self::Trapper => 0x16A34A,
        }
    }
}

/// 对局槽位控制器：本地人类玩家或内置/Python AI Bot。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotController {
    Human(usize),
    Bot(BotKind),
}

impl SlotController {
    pub const fn is_human(self) -> bool {
        matches!(self, Self::Human(_))
    }
}

/// Tab 2 多人/乱斗的 3 态编队模式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MultiMode {
    #[default]
    Ffa,
    Team2v2,
    CustomTeams,
}

/// 从菜单发出的自定义对局配置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchConfig {
    pub label: String,
    pub slots: Vec<SlotController>,
    pub brawl: bool,
    pub large_maze: bool,
    pub team_2v2: bool,
    pub team_3v3: bool,
    pub custom_teams: Option<Vec<u8>>,
}

#[allow(dead_code)]
pub type InteractiveMatchConfig = MatchConfig;

impl MatchConfig {
    pub fn from_game_mode(mode: GameMode) -> Self {
        let slots = match mode {
            GameMode::VersusLaika => vec![SlotController::Human(0), SlotController::Bot(BotKind::Laika)],
            GameMode::LocalTwo => vec![SlotController::Human(0), SlotController::Human(1)],
            GameMode::LocalThree => vec![
                SlotController::Human(0),
                SlotController::Human(1),
                SlotController::Human(2),
            ],
            GameMode::LaikaDuel => vec![SlotController::Bot(BotKind::Laika); 2],
            GameMode::LaikaTriple => vec![SlotController::Bot(BotKind::Laika); 3],
            GameMode::TeamThree => vec![SlotController::Bot(BotKind::Laika); 6],
        };
        Self {
            label: mode.label().to_string(),
            slots,
            brawl: mode == GameMode::TeamThree,
            large_maze: mode == GameMode::TeamThree,
            team_2v2: false,
            team_3v3: mode == GameMode::TeamThree,
            custom_teams: None,
        }
    }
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
            Self::Multi => "多人/乱斗",
            Self::Settings => "对战设置",
            Self::Replay => "回放工坊",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayEntry {
    pub filename: String,
    pub display_title: String,
    pub path: PathBuf,
    pub size_bytes: u64,
}

impl ReplayEntry {
    pub fn size_label(&self) -> String {
        if self.size_bytes >= 1024 * 1024 {
            format!("{:.1} MB", self.size_bytes as f64 / (1024.0 * 1024.0))
        } else if self.size_bytes >= 1024 {
            format!("{:.1} KB", self.size_bytes as f64 / 1024.0)
        } else {
            format!("{} B", self.size_bytes)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CrateSpawnSpeed {
    Quarter,
    Half,
    #[default]
    Normal,
    Double,
    Brawl,
}

impl CrateSpawnSpeed {
    const CHOICES: [Self; 5] = [
        Self::Quarter,
        Self::Half,
        Self::Normal,
        Self::Double,
        Self::Brawl,
    ];

    /// AS2 以此值乘等待时间。快速乱斗取常规间隔的 5%。
    pub const fn delay_multiplier(self) -> f64 {
        match self {
            Self::Quarter => 0.25,
            Self::Half => 0.5,
            Self::Normal => 1.0,
            Self::Double => 2.0,
            Self::Brawl => 0.05,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Quarter => "0.25×",
            Self::Half => "0.5×",
            Self::Normal => "1×",
            Self::Double => "2×",
            Self::Brawl => "乱斗",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GamePreferences {
    weapons: [bool; SPECIALS.len()],
    max_bullets: u8,
    max_crates: u8,
    pub crate_spawn_speed: CrateSpawnSpeed,
    pub use_smooth_collision: bool,
    pub random_opening: bool,
}

impl Default for GamePreferences {
    fn default() -> Self {
        Self {
            weapons: [true; SPECIALS.len()],
            max_bullets: 5,
            max_crates: 3,
            crate_spawn_speed: CrateSpawnSpeed::Normal,
            use_smooth_collision: true,
            random_opening: false,
        }
    }
}

impl GamePreferences {
    pub const fn max_bullets(&self) -> u8 {
        self.max_bullets
    }

    pub fn set_max_bullets(&mut self, value: u8) {
        self.max_bullets = value.clamp(1, 10);
    }

    pub const fn max_crates(&self) -> u8 {
        self.max_crates
    }

    pub fn set_max_crates(&mut self, value: u8) {
        self.max_crates = value.min(6);
    }

    pub fn enabled_weapons(&self) -> impl Iterator<Item = WeaponKind> + '_ {
        SPECIALS
            .into_iter()
            .zip(self.weapons)
            .filter_map(|(weapon, enabled)| enabled.then_some(weapon))
    }

    pub fn weapon_enabled(&self, weapon: WeaponKind) -> bool {
        self.enabled_weapons().any(|enabled| enabled == weapon)
    }

    pub fn set_weapon_enabled(&mut self, weapon: WeaponKind, enabled: bool) {
        if let Some(index) = SPECIALS.iter().position(|&candidate| candidate == weapon) {
            self.weapons[index] = enabled;
        }
    }

    pub fn set_all_weapons(&mut self, enabled: bool) {
        self.weapons.fill(enabled);
    }

    /// `reachable` 为 `None` 时计算首箱间隔，否则计算之后的间隔。
    #[allow(dead_code)]
    pub fn crate_spawn_delay(
        &self,
        rng: &mut impl GameRng,
        reachable: Option<NonZeroUsize>,
    ) -> f64 {
        let base = CRATESPAWNTIMEBASE + rng.rand_int(CRATESPAWNTIMERANDOM);
        let size_delay =
            reachable.map_or(0.0, |count| CRATESPAWNMAZESIZESCALE / count.get() as f64);
        (f64::from(base) + size_delay) * self.crate_spawn_speed.delay_multiplier()
    }

    pub fn battle_settings(&self) -> BattleSettings {
        BattleSettings {
            max_bullets: usize::from(self.max_bullets),
            use_smooth_collision: self.use_smooth_collision,
        }
    }

    pub fn crate_settings(&self, brawl_override: bool) -> CrateSettings {
        if brawl_override {
            // 第一波严格保持原版 1.0x 时间触发（避免开局抢箱互秒），第一波后再按更高上限补箱。
            CrateSettings::new(usize::from(self.max_crates.max(5)), 1.0)
        } else {
            CrateSettings::new(
                usize::from(self.max_crates),
                self.crate_spawn_speed.delay_multiplier(),
            )
        }
    }

    pub fn new_random_battle(
        &self,
        mode: GameMode,
        fixed_maze: Option<MazeOptions>,
        seed: u64,
    ) -> Result<Battle, BattleError> {
        let crates = self.crate_settings(false);
        let mut battle = Battle::new_random_round_with_options(
            mode.participants().len(),
            self.battle_settings().with_crates(crates),
            fixed_maze,
            seed,
        )?;
        self.configure_new_round(&mut battle, seed);
        Ok(battle)
    }

    pub fn apply_weapon_pool(&self, battle: &mut Battle) {
        let weapons: Vec<_> = self.enabled_weapons().collect();
        battle.set_enabled_specials(if self.max_crates == 0 { &[] } else { &weapons });
    }

    pub fn configure_new_round(&self, battle: &mut Battle, seed: u64) {
        self.apply_weapon_pool(battle);
        let weapons: Vec<_> = self.enabled_weapons().collect();
        if !self.random_opening || weapons.is_empty() {
            return;
        }

        let mut rng =
            SplitMix64::new(seed ^ battle.round_number().wrapping_mul(0xD133_71C9_5A2B_61E3));
        let brawl = self.crate_spawn_speed == CrateSpawnSpeed::Brawl;
        let choice_count = weapons.len() + usize::from(brawl);
        for id in 0..battle.tanks().len() {
            let choice = rng.rand_int(choice_count as u32) as usize;
            if let Some(&weapon) = weapons.get(choice) {
                battle.debug_set_weapon(id, weapon);
                if brawl && rng.rand_int(5) == 0 {
                    battle.set_equipment(id, Some(EquipmentKind::Shield));
                }
            } else {
                battle.set_equipment(id, Some(EquipmentKind::ElToro));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameMode {
    #[default]
    VersusLaika,
    LocalTwo,
    LocalThree,
    LaikaDuel,
    LaikaTriple,
    TeamThree,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Participant {
    pub name: &'static str,
    pub rgb: u32,
    pub is_ai: bool,
}

const P1: Participant = Participant {
    name: "玩家 1",
    rgb: 0xFF0000,
    is_ai: false,
};
const P2: Participant = Participant {
    name: "玩家 2",
    rgb: 0x00AA00,
    is_ai: false,
};
const P3: Participant = Participant {
    name: "玩家 3",
    rgb: 0x1A53FF,
    is_ai: false,
};
const LAIKA: Participant = Participant {
    name: "Laika",
    rgb: 0x262626,
    is_ai: true,
};
const LAIKA_ONE: Participant = Participant {
    name: "Laika 1",
    rgb: P1.rgb,
    is_ai: true,
};
const LAIKA_TWO: Participant = Participant {
    name: "Laika 2",
    rgb: P2.rgb,
    is_ai: true,
};
const LAIKA_THREE: Participant = Participant {
    name: "Laika 3",
    rgb: P3.rgb,
    is_ai: true,
};

const SLOT_COLORS: [u32; 16] = [
    0xE61919, 0x19A819, 0x1A53FF, 0xE67E22, 0x9B30FF, 0x00B8CC, 0xE62E8A, 0xC89B00,
    0x14B896, 0xFF5E52, 0x4F46E5, 0x84CC16, 0x0EA5E9, 0xE11D48, 0xD97706, 0xC026D3,
];

const TEAM_META: [(&str, &str, u32, u32, u32, u32); 4] = [
    ("红队", "红", 0xE61919, 0xFFF4F3, 0xF5B5B2, 0xFFE4E2),
    ("蓝队", "蓝", 0x1A53FF, 0xF2F6FF, 0xA8C2FF, 0xE2ECFF),
    ("绿队", "绿", 0x19A832, 0xEFFDF2, 0x86EFAC, 0xDCFCE7),
    ("黄队", "黄", 0xE68A00, 0xFFF8EB, 0xFCD34D, 0xFEF3C7),
];

pub const fn team_color_rgb(team_id: u8) -> u32 {
    TEAM_META[(team_id % 4) as usize].2
}

pub const fn team_name_cn(team_id: u8) -> &'static str {
    TEAM_META[(team_id % 4) as usize].0
}

impl GameMode {
    pub const CHOICES: [Self; 4] = [
        Self::VersusLaika,
        Self::LocalTwo,
        Self::LocalThree,
        Self::LaikaDuel,
    ];

    pub const fn participants(self) -> &'static [Participant] {
        match self {
            Self::VersusLaika => &[P1, LAIKA],
            Self::LocalTwo => &[P1, P2],
            Self::LocalThree => &[P1, P2, P3],
            Self::LaikaDuel => &[LAIKA_ONE, LAIKA],
            Self::LaikaTriple => &[LAIKA_ONE, LAIKA_TWO, LAIKA_THREE],
            Self::TeamThree => &[
                Participant {
                    name: "RED 1",
                    rgb: 0xFF0000,
                    is_ai: true,
                },
                Participant {
                    name: "RED 2",
                    rgb: 0xCC1616,
                    is_ai: true,
                },
                Participant {
                    name: "RED 3",
                    rgb: 0xF0381C,
                    is_ai: true,
                },
                Participant {
                    name: "BLUE 1",
                    rgb: 0x1A53FF,
                    is_ai: true,
                },
                Participant {
                    name: "BLUE 2",
                    rgb: 0x1540CC,
                    is_ai: true,
                },
                Participant {
                    name: "BLUE 3",
                    rgb: 0x2074F0,
                    is_ai: true,
                },
            ],
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::VersusLaika => "1P 对战 Laika",
            Self::LocalTwo => "2P 本地对战",
            Self::LocalThree => "3P 本地对战",
            Self::LaikaDuel => "双 Laika 原版混战",
            Self::LaikaTriple => "三 Laika 原版混战",
            Self::TeamThree => "3v3 Laika 大地图团战",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    ToggleModes,
    ToggleSettings,
    /// 菜单打开时的数字快捷键 1–4（切换 4 个标签页）。
    ModeNumber(u8),
    Enter,
    Escape,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEvent {
    Ignored,
    Consumed,
    StartMatch(MatchConfig),
    ApplySettings(GamePreferences),
    RestartRound,
    ToggleBrawl,
    SpawnCrate,
    ToggleAudio,
    CyclePacing,
    SetPacingIndex(usize),
    ToggleTrails,
    CycleHudLabels,
    GrantWeapon(WeaponKind),
    GrantEquipment(EquipmentKind),
    StartReplay(PathBuf),
    ExitReplay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundSummary {
    Winner(TankId),
    Draw,
}

#[derive(Clone, Debug)]
pub struct NameTag {
    pub name: String,
    pub rgb: u32,
    pub center: Point,
    pub opacity: u8,
}

/// 同步来自宿主运行时的显示状态，供右侧快捷栏和设置面板实时高亮。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeUiState {
    pub brawl_active: bool,
    pub audio_muted: bool,
    pub pacing_index: usize,
    pub pacing_short: &'static str,
    pub trails_enabled: bool,
    pub label_mode_short: &'static str,
    pub in_replay: bool,
    pub active_replay_name: Option<String>,
}

impl Default for RuntimeUiState {
    fn default() -> Self {
        Self {
            brawl_active: false,
            audio_muted: false,
            pacing_index: 3, // 60Hz default
            pacing_short: "60Hz",
            trails_enabled: false,
            label_mode_short: "透标",
            in_replay: false,
            active_replay_name: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HitTarget {
    // Right Quick-Action Side Rail
    RailMenu,
    RailQuickDuel,
    RailRestart,
    RailBrawl,
    RailCrate,
    RailAudio,
    RailPacing,
    RailSettings,
    RailExitReplay,
    // Modal Header
    Tab(MenuTab),
    CloseModal,
    // Tab 1: 1v1 Duel
    DuelBot(usize),
    DuelRuleClassic,
    DuelRuleBrawl,
    DuelLargeMaze,
    DuelStart,
    ResumeMatch,
    // Tab 2: Multi / Brawl
    MultiModeFfa,
    MultiMode2v2,
    MultiModeCustom,
    MultiAddBot,
    MultiRemoveBot,
    MultiAddFour,
    MultiBrawl,
    MultiLargeMaze,
    MultiP1Cycle,
    MultiP1Remove,
    MultiSlotCycle(usize),
    MultiSlotTeamCycle(usize),
    MultiPreset2pLocal,
    MultiPreset4pAllstar,
    MultiPreset2v2Elite,
    MultiPreset3v3Large,
    MultiPreset1v3Boss,
    MultiPreset4v4Legion,
    MultiPreset8v8Epic,
    MultiPreset16pFfa,
    SandboxWeapon(WeaponKind),
    SandboxEquip(EquipmentKind),
    SandboxCrate,
    MultiStart,
    // Tab 3: Settings
    SettingAllWeapons,
    SettingWeapon(usize),
    SettingBullets(i8),
    SettingCrates(i8),
    SettingCrateSpeed(usize),
    SettingSmoothCollision,
    SettingRandomOpening,
    SettingPacing(usize),
    SettingTrails,
    SettingHudLabels,
    SettingAudio,
    SettingDefaults,
    SettingApplyClose,
    // Tab 4: Replay Workshop
    ReplayRefresh,
    ReplayExit,
    ReplayPlay(usize),
}

#[derive(Debug)]
pub struct MenuOverlayState {
    menu_open: bool,
    active_tab: MenuTab,
    preferences: GamePreferences,
    round_start: Option<(u64, u64)>,
    active_names: Vec<String>,
    active_colors: Vec<u32>,
    active_team_2v2: bool,
    active_custom_teams: Option<Vec<u8>>,
    // Tab 1: 1v1 state
    duel_bot: BotKind,
    duel_brawl: bool,
    duel_large_maze: bool,
    // Tab 2: Multi / Brawl roster state
    multi_mode: MultiMode,
    multi_p1: SlotController,
    multi_bot_slots: Vec<BotKind>,
    multi_slot_teams: [u8; tank_core::MAX_TANKS],
    multi_brawl: bool,
    multi_large_maze: bool,
    sandbox_feedback: Option<String>,
    // Tab 4: Replay entries
    replays: Vec<ReplayEntry>,
    // Live synced host state
    runtime: RuntimeUiState,
    // Hover state
    hovered: Option<HitTarget>,
}

impl Default for MenuOverlayState {
    fn default() -> Self {
        let mut state = Self {
            menu_open: false,
            active_tab: MenuTab::Duel,
            preferences: GamePreferences::default(),
            round_start: None,
            active_names: vec!["玩家 1".to_string(), "Laika".to_string()],
            active_colors: vec![0xE61919, 0x262626],
            active_team_2v2: false,
            active_custom_teams: None,
            duel_bot: BotKind::Laika,
            duel_brawl: false,
            duel_large_maze: false,
            multi_mode: MultiMode::Ffa,
            multi_p1: SlotController::Human(0),
            multi_bot_slots: vec![BotKind::Master4399, BotKind::Sniper, BotKind::Rusher],
            multi_slot_teams: [0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1],
            multi_brawl: false,
            multi_large_maze: true,
            sandbox_feedback: None,
            replays: Vec::new(),
            runtime: RuntimeUiState::default(),
            hovered: None,
        };
        state.refresh_replays();
        state
    }
}

impl MenuOverlayState {
    pub const fn preferences(&self) -> &GamePreferences {
        &self.preferences
    }

    pub fn enable_brawl_defaults(&mut self) {
        self.preferences.set_max_crates(5);
        self.preferences.crate_spawn_speed = CrateSpawnSpeed::Half;
        self.duel_brawl = true;
        self.multi_brawl = true;
    }

    pub const fn pauses_battle(&self) -> bool {
        self.menu_open
    }

    #[allow(dead_code)]
    pub const fn active_tab(&self) -> MenuTab {
        self.active_tab
    }

    pub fn open_tab(&mut self, tab: MenuTab) {
        self.active_tab = tab;
        self.menu_open = true;
        if tab == MenuTab::Replay {
            self.refresh_replays();
        }
    }

    #[allow(dead_code)]
    pub fn close(&mut self) {
        self.menu_open = false;
    }

    pub fn toggle_menu(&mut self) {
        self.menu_open = !self.menu_open;
        if self.menu_open && self.active_tab == MenuTab::Replay {
            self.refresh_replays();
        }
    }

    pub fn sync_runtime(&mut self, runtime: RuntimeUiState) {
        self.runtime = runtime;
    }

    pub fn set_sandbox_feedback(&mut self, msg: impl Into<String>) {
        self.sandbox_feedback = Some(msg.into());
    }

    #[allow(dead_code)]
    pub fn set_duel_bot(&mut self, bot: BotKind) {
        self.duel_bot = bot;
    }

    #[allow(dead_code)]
    pub fn set_duel_brawl(&mut self, brawl: bool) {
        self.duel_brawl = brawl;
    }

    pub fn refresh_replays(&mut self) {
        self.replays = scan_sample_replays();
    }

    /// 兼容既有调用：使用 `GameMode` 更新当前对局显示名与颜色并关闭菜单。
    pub fn start_match(&mut self, mode: GameMode, snapshot: &RenderSnapshot) {
        let participants = mode.participants();
        let names = participants.iter().map(|p| p.name.to_string()).collect();
        let colors = participants.iter().map(|p| p.rgb).collect();
        self.start_custom_match(names, colors, false, None, snapshot);
    }

    pub fn start_custom_match(
        &mut self,
        names: Vec<String>,
        colors: Vec<u32>,
        team_2v2: bool,
        custom_teams: Option<Vec<u8>>,
        snapshot: &RenderSnapshot,
    ) {
        self.active_names = names;
        self.active_colors = colors;
        self.active_team_2v2 = team_2v2;
        self.active_custom_teams = custom_teams;
        self.menu_open = false;
        self.round_start = None;
        self.sandbox_feedback = None;
        self.observe_snapshot(snapshot);
    }

    #[allow(dead_code)]
    pub fn apply_preset_8v8(&mut self) {
        self.multi_mode = MultiMode::CustomTeams;
        self.multi_bot_slots = vec![
            BotKind::Master4399,
            BotKind::Sniper,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Rusher,
            BotKind::Trapper,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
        ];
        for i in 0..8 {
            self.multi_slot_teams[i] = 0;
        }
        for i in 8..16 {
            self.multi_slot_teams[i] = 1;
        }
        self.multi_large_maze = true;
        self.sandbox_feedback = Some("已填充 8v8史诗 (16P · 14×9超大迷宫)，点击下方开始！".to_string());
    }

    #[allow(dead_code)]
    pub fn apply_preset_16p_ffa(&mut self) {
        self.multi_mode = MultiMode::Ffa;
        self.multi_bot_slots = vec![
            BotKind::Master4399,
            BotKind::Sniper,
            BotKind::Rusher,
            BotKind::Trapper,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
            BotKind::Laika,
        ];
        self.multi_large_maze = true;
        self.sandbox_feedback = Some("已填充 16人自由混战 (14×9超大迷宫)，点击下方开始！".to_string());
    }

    fn multi_total_players(&self) -> usize {
        match self.multi_mode {
            MultiMode::Team2v2 => 4,
            MultiMode::Ffa | MultiMode::CustomTeams => {
                self.multi_bot_slots.len().clamp(1, tank_core::MAX_TANKS - 1) + 1
            }
        }
    }

    fn custom_teams_for_count(&self, total: usize) -> (Vec<u8>, bool) {
        let mut teams: Vec<u8> = self.multi_slot_teams.iter().take(total).copied().collect();
        let first = teams.first().copied().unwrap_or(0);
        let has_two = teams.iter().any(|&t| t != first);
        if !has_two && teams.len() >= 2 {
            if let Some(last) = teams.last_mut() {
                *last = (first + 1) % 4;
            }
        }
        (teams, has_two)
    }

    fn custom_teams_ratio_tag(teams: &[u8]) -> String {
        let mut counts = [0usize; 4];
        for &t in teams {
            counts[(t % 4) as usize] += 1;
        }
        counts
            .iter()
            .filter(|&&c| c > 0)
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join("v")
    }

    fn next_balanced_team(&self, count_before: usize) -> u8 {
        let red = self.multi_slot_teams[..count_before]
            .iter()
            .filter(|&&t| t == 0)
            .count();
        let blue = self.multi_slot_teams[..count_before]
            .iter()
            .filter(|&&t| t == 1)
            .count();
        if blue < red { 1 } else { 0 }
    }

    pub fn observe_snapshot(&mut self, snapshot: &RenderSnapshot) {
        let round = snapshot.round_number();
        if self.round_start.is_none_or(|(current, _)| round > current) {
            self.round_start = Some((round, snapshot.tick()));
        }
    }

    pub fn build_duel_config(&self) -> MatchConfig {
        let rule_tag = if self.duel_brawl { "乱斗1v1" } else { "经典1v1" };
        MatchConfig {
            label: format!("1P vs {} · {rule_tag}", self.duel_bot.name()),
            slots: vec![SlotController::Human(0), SlotController::Bot(self.duel_bot)],
            brawl: self.duel_brawl,
            large_maze: self.duel_large_maze,
            team_2v2: false,
            team_3v3: false,
            custom_teams: None,
        }
    }

    fn can_remove_p1(&self, total_players: usize) -> bool {
        self.multi_p1.is_human()
            && self.multi_mode != MultiMode::Team2v2
            && total_players >= 3
            && self.multi_bot_slots.len() >= 2
    }

    fn next_p1_controller(cur: SlotController) -> SlotController {
        match cur {
            SlotController::Human(_) => SlotController::Bot(BotKind::Laika),
            SlotController::Bot(BotKind::Trapper) => SlotController::Human(0),
            SlotController::Bot(bot) => SlotController::Bot(bot.next()),
        }
    }

    pub fn build_multi_config(&self) -> MatchConfig {
        let mut slots = Vec::with_capacity(self.multi_bot_slots.len() + 1);
        slots.push(self.multi_p1);
        match self.multi_mode {
            MultiMode::Team2v2 => {
                for i in 0..3 {
                    let bot = self.multi_bot_slots.get(i).copied().unwrap_or(BotKind::Laika);
                    slots.push(SlotController::Bot(bot));
                }
                let label = if self.multi_brawl {
                    "2v2 乱斗团队战".to_string()
                } else {
                    "2v2 团队战".to_string()
                };
                MatchConfig {
                    label,
                    slots,
                    brawl: self.multi_brawl,
                    large_maze: self.multi_large_maze,
                    team_2v2: true,
                    team_3v3: false,
                    custom_teams: None,
                }
            }
            MultiMode::CustomTeams => {
                let bot_count = self.multi_bot_slots.len().clamp(1, tank_core::MAX_TANKS - 1);
                for &bot in self.multi_bot_slots.iter().take(bot_count) {
                    slots.push(SlotController::Bot(bot));
                }
                let total = slots.len();
                let (teams, _) = self.custom_teams_for_count(total);
                let ratio = Self::custom_teams_ratio_tag(&teams);
                let label = if self.multi_brawl {
                    format!("{ratio} 自定义乱斗")
                } else {
                    format!("{ratio} 自定义分队")
                };
                MatchConfig {
                    label,
                    slots,
                    brawl: self.multi_brawl,
                    large_maze: self.multi_large_maze || total >= 4,
                    team_2v2: false,
                    team_3v3: false,
                    custom_teams: Some(teams),
                }
            }
            MultiMode::Ffa => {
                let bot_count = self.multi_bot_slots.len().clamp(1, tank_core::MAX_TANKS - 1);
                for &bot in self.multi_bot_slots.iter().take(bot_count) {
                    slots.push(SlotController::Bot(bot));
                }
                let total = slots.len();
                let label = if self.multi_brawl {
                    format!("{total}P 护盾乱斗")
                } else {
                    format!("{total}P 自由混战")
                };
                MatchConfig {
                    label,
                    slots,
                    brawl: self.multi_brawl,
                    large_maze: self.multi_large_maze,
                    team_2v2: false,
                    team_3v3: false,
                    custom_teams: None,
                }
            }
        }
    }

    pub fn key(&mut self, key: MenuKey) -> MenuEvent {
        match key {
            MenuKey::ToggleModes => {
                self.toggle_menu();
                MenuEvent::Consumed
            }
            MenuKey::ToggleSettings => {
                if self.menu_open && self.active_tab == MenuTab::Settings {
                    self.menu_open = false;
                } else {
                    self.open_tab(MenuTab::Settings);
                }
                MenuEvent::Consumed
            }
            MenuKey::Escape => {
                if self.menu_open {
                    self.menu_open = false;
                } else {
                    self.open_tab(self.active_tab);
                }
                MenuEvent::Consumed
            }
            MenuKey::ModeNumber(num) if self.menu_open => {
                if let Some(&tab) = num
                    .checked_sub(1)
                    .and_then(|i| MenuTab::ALL.get(usize::from(i)))
                {
                    self.open_tab(tab);
                }
                MenuEvent::Consumed
            }
            MenuKey::Enter if self.menu_open => match self.active_tab {
                MenuTab::Duel => MenuEvent::StartMatch(self.build_duel_config()),
                MenuTab::Multi => MenuEvent::StartMatch(self.build_multi_config()),
                MenuTab::Settings => {
                    self.menu_open = false;
                    MenuEvent::ApplySettings(self.preferences)
                }
                MenuTab::Replay => {
                    if let Some(first) = self.replays.first() {
                        self.menu_open = false;
                        MenuEvent::StartReplay(first.path.clone())
                    } else {
                        MenuEvent::Consumed
                    }
                }
            },
            _ if self.menu_open => MenuEvent::Consumed,
            _ => MenuEvent::Ignored,
        }
    }

    /// 每帧更新鼠标悬停目标（窗口像素坐标）。
    pub fn set_hover(&mut self, cursor: Option<(f32, f32)>, window_size: (usize, usize)) {
        self.hovered = cursor.and_then(|(mx, my)| self.hit_test(mx, my, window_size));
    }

    /// 窗口像素坐标点击测试与事件派发。
    pub fn click_window(&mut self, mx: f32, my: f32, window_size: (usize, usize)) -> MenuEvent {
        let target = self.hit_test(mx, my, window_size);
        if let Some(hit) = target {
            return self.activate(hit);
        }
        // 弹窗打开时点击半透明遮罩外部直接收起菜单，防止误穿到战场。
        if self.menu_open {
            let layout = ModalLayout::for_window(window_size);
            if !layout.card_win.contains(mx, my) {
                self.menu_open = false;
            }
            return MenuEvent::Consumed;
        }
        MenuEvent::Ignored
    }

    fn hit_test(&self, mx: f32, my: f32, window_size: (usize, usize)) -> Option<HitTarget> {
        // 1. Always check Right Quick-Action Side Rail (except if modal card covers it)
        let modal = ModalLayout::for_window(window_size);
        if self.menu_open && modal.card_win.contains(mx, my) {
            let (lx, ly) = modal.to_local(mx, my);
            return self.hit_test_modal_local(lx, ly);
        }
        let rail = RailLayout::for_window(window_size, self.runtime.in_replay);
        for (target, area) in rail.buttons() {
            if area.contains(mx, my) {
                return Some(target);
            }
        }
        None
    }

    fn hit_test_modal_local(&self, x: f32, y: f32) -> Option<HitTarget> {
        if MODAL_CLOSE.contains(x, y) {
            return Some(HitTarget::CloseModal);
        }
        for (idx, &tab) in MenuTab::ALL.iter().enumerate() {
            if modal_tab_rect(idx).contains(x, y) {
                return Some(HitTarget::Tab(tab));
            }
        }
        match self.active_tab {
            MenuTab::Duel => {
                for idx in 0..BotKind::ALL.len() {
                    if duel_bot_card(idx).contains(x, y) {
                        return Some(HitTarget::DuelBot(idx));
                    }
                }
                if DUEL_RULE_CLASSIC.contains(x, y) {
                    return Some(HitTarget::DuelRuleClassic);
                }
                if DUEL_RULE_BRAWL.contains(x, y) {
                    return Some(HitTarget::DuelRuleBrawl);
                }
                if DUEL_LARGE_MAZE.contains(x, y) {
                    return Some(HitTarget::DuelLargeMaze);
                }
                if DUEL_START_BTN.contains(x, y) {
                    return Some(HitTarget::DuelStart);
                }
                if RESUME_BTN.contains(x, y) {
                    return Some(HitTarget::ResumeMatch);
                }
            }
            MenuTab::Multi => {
                if MULTI_MODE_FFA.contains(x, y) {
                    return Some(HitTarget::MultiModeFfa);
                }
                if MULTI_MODE_2V2.contains(x, y) {
                    return Some(HitTarget::MultiMode2v2);
                }
                if MULTI_MODE_CUSTOM.contains(x, y) {
                    return Some(HitTarget::MultiModeCustom);
                }
                if self.multi_mode != MultiMode::Team2v2 {
                    if MULTI_ADD_BTN.contains(x, y) {
                        return Some(HitTarget::MultiAddBot);
                    }
                    if MULTI_DEL_BTN.contains(x, y) {
                        return Some(HitTarget::MultiRemoveBot);
                    }
                    if MULTI_ADD4_BTN.contains(x, y) {
                        return Some(HitTarget::MultiAddFour);
                    }
                }
                if MULTI_BRAWL_CHK.contains(x, y) {
                    return Some(HitTarget::MultiBrawl);
                }
                if MULTI_MAZE_CHK.contains(x, y) {
                    return Some(HitTarget::MultiLargeMaze);
                }
                let total = self.multi_total_players();
                if self.multi_mode == MultiMode::CustomTeams {
                    for slot_idx in 0..total {
                        if multi_slot_team_pill(slot_idx, total).contains(x, y) {
                            return Some(HitTarget::MultiSlotTeamCycle(slot_idx));
                        }
                    }
                }
                if self.can_remove_p1(total) && multi_p1_remove_pill(total).contains(x, y) {
                    return Some(HitTarget::MultiP1Remove);
                }
                if multi_slot_card(0, total).contains(x, y) {
                    return Some(HitTarget::MultiP1Cycle);
                }
                for bot_idx in 0..(total - 1) {
                    if multi_slot_card(bot_idx + 1, total).contains(x, y) {
                        return Some(HitTarget::MultiSlotCycle(bot_idx));
                    }
                }
                for (target, area) in MULTI_PRESETS {
                    if area.contains(x, y) {
                        return Some(target);
                    }
                }
                for (target, area) in SANDBOX_PILLS {
                    if area.contains(x, y) {
                        return Some(target);
                    }
                }
                if DUEL_START_BTN.contains(x, y) {
                    return Some(HitTarget::MultiStart);
                }
                if RESUME_BTN.contains(x, y) {
                    return Some(HitTarget::ResumeMatch);
                }
            }
            MenuTab::Settings => {
                if SET_ALL_WEAPONS.contains(x, y) {
                    return Some(HitTarget::SettingAllWeapons);
                }
                for idx in 0..SPECIALS.len() {
                    if setting_weapon_row(idx).contains(x, y) {
                        return Some(HitTarget::SettingWeapon(idx));
                    }
                }
                if setting_stepper_btn(SET_BULLETS_Y, -1).contains(x, y) {
                    return Some(HitTarget::SettingBullets(-1));
                }
                if setting_stepper_btn(SET_BULLETS_Y, 1).contains(x, y) {
                    return Some(HitTarget::SettingBullets(1));
                }
                if setting_stepper_btn(SET_CRATES_Y, -1).contains(x, y) {
                    return Some(HitTarget::SettingCrates(-1));
                }
                if setting_stepper_btn(SET_CRATES_Y, 1).contains(x, y) {
                    return Some(HitTarget::SettingCrates(1));
                }
                for idx in 0..CrateSpawnSpeed::CHOICES.len() {
                    if setting_crate_speed_pill(idx).contains(x, y) {
                        return Some(HitTarget::SettingCrateSpeed(idx));
                    }
                }
                if SET_SMOOTH_SWITCH.contains(x, y) {
                    return Some(HitTarget::SettingSmoothCollision);
                }
                if SET_RANDOM_SWITCH.contains(x, y) {
                    return Some(HitTarget::SettingRandomOpening);
                }
                for idx in 0..5 {
                    if setting_pacing_pill(idx).contains(x, y) {
                        return Some(HitTarget::SettingPacing(idx));
                    }
                }
                if SET_TRAILS_BTN.contains(x, y) {
                    return Some(HitTarget::SettingTrails);
                }
                if SET_HUD_BTN.contains(x, y) {
                    return Some(HitTarget::SettingHudLabels);
                }
                if SET_AUDIO_BTN.contains(x, y) {
                    return Some(HitTarget::SettingAudio);
                }
                if SET_DEFAULTS_BTN.contains(x, y) {
                    return Some(HitTarget::SettingDefaults);
                }
                if SET_APPLY_BTN.contains(x, y) {
                    return Some(HitTarget::SettingApplyClose);
                }
            }
            MenuTab::Replay => {
                if REPLAY_REFRESH_BTN.contains(x, y) {
                    return Some(HitTarget::ReplayRefresh);
                }
                if self.runtime.in_replay && REPLAY_EXIT_BTN.contains(x, y) {
                    return Some(HitTarget::ReplayExit);
                }
                for idx in 0..self.replays.len().min(5) {
                    if replay_card(idx).contains(x, y) {
                        return Some(HitTarget::ReplayPlay(idx));
                    }
                }
                if RESUME_BTN.contains(x, y) || DUEL_START_BTN.contains(x, y) {
                    if self.runtime.in_replay && DUEL_START_BTN.contains(x, y) {
                        return Some(HitTarget::ReplayExit);
                    }
                    return Some(HitTarget::ResumeMatch);
                }
            }
        }
        None
    }

    fn activate(&mut self, target: HitTarget) -> MenuEvent {
        match target {
            HitTarget::RailMenu => {
                self.toggle_menu();
                MenuEvent::Consumed
            }
            HitTarget::RailQuickDuel => {
                self.open_tab(MenuTab::Duel);
                MenuEvent::Consumed
            }
            HitTarget::RailRestart => {
                self.menu_open = false;
                MenuEvent::RestartRound
            }
            HitTarget::RailBrawl => MenuEvent::ToggleBrawl,
            HitTarget::RailCrate => MenuEvent::SpawnCrate,
            HitTarget::RailAudio => MenuEvent::ToggleAudio,
            HitTarget::RailPacing => MenuEvent::CyclePacing,
            HitTarget::RailSettings => {
                self.open_tab(MenuTab::Settings);
                MenuEvent::Consumed
            }
            HitTarget::RailExitReplay | HitTarget::ReplayExit => {
                self.menu_open = false;
                MenuEvent::ExitReplay
            }
            HitTarget::Tab(tab) => {
                self.open_tab(tab);
                MenuEvent::Consumed
            }
            HitTarget::CloseModal | HitTarget::ResumeMatch => {
                self.menu_open = false;
                MenuEvent::Consumed
            }
            HitTarget::DuelBot(idx) => {
                if let Some(&bot) = BotKind::ALL.get(idx) {
                    self.duel_bot = bot;
                }
                MenuEvent::Consumed
            }
            HitTarget::DuelRuleClassic => {
                self.duel_brawl = false;
                MenuEvent::Consumed
            }
            HitTarget::DuelRuleBrawl => {
                self.duel_brawl = true;
                MenuEvent::Consumed
            }
            HitTarget::DuelLargeMaze => {
                self.duel_large_maze = !self.duel_large_maze;
                MenuEvent::Consumed
            }
            HitTarget::DuelStart => {
                self.menu_open = false;
                MenuEvent::StartMatch(self.build_duel_config())
            }
            HitTarget::MultiModeFfa => {
                self.multi_mode = MultiMode::Ffa;
                if self.multi_bot_slots.is_empty() {
                    self.multi_bot_slots.push(BotKind::Laika);
                }
                MenuEvent::Consumed
            }
            HitTarget::MultiMode2v2 => {
                self.multi_mode = MultiMode::Team2v2;
                while self.multi_bot_slots.len() < 3 {
                    self.multi_bot_slots.push(BotKind::Laika);
                }
                self.multi_large_maze = true;
                MenuEvent::Consumed
            }
            HitTarget::MultiModeCustom => {
                self.multi_mode = MultiMode::CustomTeams;
                if self.multi_bot_slots.is_empty() {
                    self.multi_bot_slots.push(BotKind::Laika);
                }
                let total = self.multi_total_players();
                let first = self.multi_slot_teams[0];
                if self.multi_slot_teams[..total].iter().all(|&t| t == first) {
                    let half = total / 2;
                    for i in 0..total {
                        self.multi_slot_teams[i] = u8::from(i >= half);
                    }
                }
                self.multi_large_maze = true;
                MenuEvent::Consumed
            }
            HitTarget::MultiAddBot => {
                let max_bots = tank_core::MAX_TANKS - 1;
                if self.multi_bot_slots.len() < max_bots {
                    let cur_total = self.multi_bot_slots.len() + 1;
                    let next = if self.multi_bot_slots.len() < 4 {
                        BotKind::ALL[(self.multi_bot_slots.len() + 1) % BotKind::ALL.len()]
                    } else {
                        BotKind::Laika
                    };
                    self.multi_bot_slots.push(next);
                    if cur_total < tank_core::MAX_TANKS {
                        self.multi_slot_teams[cur_total] = self.next_balanced_team(cur_total);
                    }
                }
                MenuEvent::Consumed
            }
            HitTarget::MultiAddFour => {
                let max_bots = tank_core::MAX_TANKS - 1;
                for _ in 0..4 {
                    if self.multi_bot_slots.len() >= max_bots {
                        break;
                    }
                    let cur_total = self.multi_bot_slots.len() + 1;
                    self.multi_bot_slots.push(BotKind::Laika);
                    if cur_total < tank_core::MAX_TANKS {
                        self.multi_slot_teams[cur_total] = self.next_balanced_team(cur_total);
                    }
                }
                self.multi_large_maze = true;
                MenuEvent::Consumed
            }
            HitTarget::MultiRemoveBot => {
                if self.multi_bot_slots.len() > 1 {
                    self.multi_bot_slots.pop();
                }
                MenuEvent::Consumed
            }
            HitTarget::MultiBrawl => {
                self.multi_brawl = !self.multi_brawl;
                MenuEvent::Consumed
            }
            HitTarget::MultiLargeMaze => {
                self.multi_large_maze = !self.multi_large_maze;
                MenuEvent::Consumed
            }
            HitTarget::MultiP1Cycle => {
                self.multi_p1 = Self::next_p1_controller(self.multi_p1);
                if self.multi_p1.is_human() {
                    self.sandbox_feedback = Some("1 号位已切回 玩家 1 (WASD 控制)".to_string());
                } else if let SlotController::Bot(b) = self.multi_p1 {
                    self.sandbox_feedback =
                        Some(format!("1 号位已切换为 {}（纯 AI 观战，点卡片可切回 1P）", b.name()));
                }
                MenuEvent::Consumed
            }
            HitTarget::MultiP1Remove => {
                let total = self.multi_total_players();
                if self.can_remove_p1(total) {
                    let first_bot = self.multi_bot_slots.remove(0);
                    self.multi_p1 = SlotController::Bot(first_bot);
                    for i in 0..(tank_core::MAX_TANKS - 1) {
                        self.multi_slot_teams[i] = self.multi_slot_teams[i + 1];
                    }
                    self.sandbox_feedback =
                        Some("已移出 1P（纯 AI 观战），点 1 号位卡片可随时切回玩家 1".to_string());
                }
                MenuEvent::Consumed
            }
            HitTarget::MultiSlotCycle(idx) => {
                if let Some(slot) = self.multi_bot_slots.get_mut(idx) {
                    *slot = slot.next();
                }
                MenuEvent::Consumed
            }
            HitTarget::MultiSlotTeamCycle(slot_idx) => {
                if slot_idx < self.multi_slot_teams.len() {
                    self.multi_slot_teams[slot_idx] = (self.multi_slot_teams[slot_idx] + 1) % 4;
                }
                MenuEvent::Consumed
            }
            HitTarget::MultiPreset2pLocal => {
                self.menu_open = false;
                MenuEvent::StartMatch(MatchConfig {
                    label: "双人同屏 (WASD+方向键)".to_string(),
                    slots: vec![SlotController::Human(0), SlotController::Human(1)],
                    brawl: self.multi_brawl,
                    large_maze: false,
                    team_2v2: false,
                    team_3v3: false,
                    custom_teams: None,
                })
            }
            HitTarget::MultiPreset4pAllstar => {
                self.multi_mode = MultiMode::Ffa;
                self.multi_bot_slots = vec![BotKind::Master4399, BotKind::Sniper, BotKind::Rusher];
                self.multi_large_maze = true;
                self.sandbox_feedback = Some("已填充 4P全明星 阵容，点击下方开始！".to_string());
                MenuEvent::Consumed
            }
            HitTarget::MultiPreset2v2Elite => {
                self.multi_mode = MultiMode::Team2v2;
                self.multi_bot_slots = vec![BotKind::Master4399, BotKind::Sniper, BotKind::Rusher];
                self.multi_large_maze = true;
                self.sandbox_feedback = Some("已填充 2v2巅峰 阵容，点击下方开始！".to_string());
                MenuEvent::Consumed
            }
            HitTarget::MultiPreset3v3Large => {
                self.menu_open = false;
                MenuEvent::StartMatch(MatchConfig {
                    label: "3v3 大地图乱斗".to_string(),
                    slots: vec![
                        SlotController::Bot(BotKind::Master4399),
                        SlotController::Bot(BotKind::Laika),
                        SlotController::Bot(BotKind::Rusher),
                        SlotController::Bot(BotKind::Sniper),
                        SlotController::Bot(BotKind::Laika),
                        SlotController::Bot(BotKind::Trapper),
                    ],
                    brawl: true,
                    large_maze: true,
                    team_2v2: false,
                    team_3v3: true,
                    custom_teams: None,
                })
            }
            HitTarget::MultiPreset1v3Boss => {
                self.multi_mode = MultiMode::CustomTeams;
                self.multi_bot_slots = vec![BotKind::Master4399, BotKind::Sniper, BotKind::Rusher];
                self.multi_slot_teams[0] = 0;
                self.multi_slot_teams[1] = 1;
                self.multi_slot_teams[2] = 1;
                self.multi_slot_teams[3] = 1;
                self.multi_large_maze = true;
                self.sandbox_feedback = Some("已填充 1v3首领 (红1 vs 蓝3)，点击下方开始！".to_string());
                MenuEvent::Consumed
            }
            HitTarget::MultiPreset4v4Legion => {
                self.multi_mode = MultiMode::CustomTeams;
                self.multi_bot_slots = vec![
                    BotKind::Master4399,
                    BotKind::Laika,
                    BotKind::Laika,
                    BotKind::Sniper,
                    BotKind::Rusher,
                    BotKind::Laika,
                    BotKind::Laika,
                ];
                for i in 0..4 {
                    self.multi_slot_teams[i] = 0;
                }
                for i in 4..8 {
                    self.multi_slot_teams[i] = 1;
                }
                self.multi_large_maze = true;
                self.sandbox_feedback = Some("已填充 4v4军团 (8P 团队战)，点击下方开始！".to_string());
                MenuEvent::Consumed
            }
            HitTarget::MultiPreset8v8Epic => {
                self.apply_preset_8v8();
                MenuEvent::Consumed
            }
            HitTarget::MultiPreset16pFfa => {
                self.apply_preset_16p_ffa();
                MenuEvent::Consumed
            }
            HitTarget::SandboxWeapon(weapon) => {
                self.sandbox_feedback = Some(format!("已赋予 P1: {}", weapon.name()));
                MenuEvent::GrantWeapon(weapon)
            }
            HitTarget::SandboxEquip(equip) => {
                let label = match equip {
                    EquipmentKind::Shield => "能量护盾",
                    EquipmentKind::ElToro => "公牛冲锋",
                };
                self.sandbox_feedback = Some(format!("已切换 P1 装备: {label}"));
                MenuEvent::GrantEquipment(equip)
            }
            HitTarget::SandboxCrate => {
                self.sandbox_feedback = Some("已在战场刷出道具箱".to_string());
                MenuEvent::SpawnCrate
            }
            HitTarget::MultiStart => {
                self.menu_open = false;
                MenuEvent::StartMatch(self.build_multi_config())
            }
            HitTarget::SettingAllWeapons => {
                let all_on = self.preferences.weapons.iter().all(|&e| e);
                self.preferences.set_all_weapons(!all_on);
                MenuEvent::ApplySettings(self.preferences)
            }
            HitTarget::SettingWeapon(idx) => {
                if let Some(&w) = SPECIALS.get(idx) {
                    let cur = self.preferences.weapon_enabled(w);
                    self.preferences.set_weapon_enabled(w, !cur);
                }
                MenuEvent::ApplySettings(self.preferences)
            }
            HitTarget::SettingBullets(delta) => {
                let next = self.preferences.max_bullets().saturating_add_signed(delta);
                self.preferences.set_max_bullets(next);
                MenuEvent::ApplySettings(self.preferences)
            }
            HitTarget::SettingCrates(delta) => {
                let next = self.preferences.max_crates().saturating_add_signed(delta);
                self.preferences.set_max_crates(next);
                MenuEvent::ApplySettings(self.preferences)
            }
            HitTarget::SettingCrateSpeed(idx) => {
                if let Some(&speed) = CrateSpawnSpeed::CHOICES.get(idx) {
                    self.preferences.crate_spawn_speed = speed;
                }
                MenuEvent::ApplySettings(self.preferences)
            }
            HitTarget::SettingSmoothCollision => {
                self.preferences.use_smooth_collision = !self.preferences.use_smooth_collision;
                MenuEvent::ApplySettings(self.preferences)
            }
            HitTarget::SettingRandomOpening => {
                self.preferences.random_opening = !self.preferences.random_opening;
                MenuEvent::ApplySettings(self.preferences)
            }
            HitTarget::SettingPacing(idx) => MenuEvent::SetPacingIndex(idx),
            HitTarget::SettingTrails => MenuEvent::ToggleTrails,
            HitTarget::SettingHudLabels => MenuEvent::CycleHudLabels,
            HitTarget::SettingAudio => MenuEvent::ToggleAudio,
            HitTarget::SettingDefaults => {
                self.preferences = GamePreferences::default();
                MenuEvent::ApplySettings(self.preferences)
            }
            HitTarget::SettingApplyClose => {
                self.menu_open = false;
                MenuEvent::ApplySettings(self.preferences)
            }
            HitTarget::ReplayRefresh => {
                self.refresh_replays();
                MenuEvent::Consumed
            }
            HitTarget::ReplayPlay(idx) => {
                if let Some(entry) = self.replays.get(idx) {
                    self.menu_open = false;
                    MenuEvent::StartReplay(entry.path.clone())
                } else {
                    MenuEvent::Consumed
                }
            }
        }
    }

    pub fn name_tags<'a>(
        &'a self,
        snapshot: &'a RenderSnapshot,
        origin: Point,
        position: impl Fn(TankId) -> Option<Point> + 'a,
    ) -> impl Iterator<Item = NameTag> + 'a {
        let opacity = self.tag_opacity(snapshot);
        snapshot.tanks().iter().filter_map(move |tank| {
            if opacity == 0 || !tank.alive {
                return None;
            }
            let name = self
                .active_names
                .get(tank.id)
                .cloned()
                .unwrap_or_else(|| format!("P{}", tank.id + 1));
            let rgb = self
                .active_colors
                .get(tank.id)
                .copied()
                .unwrap_or_else(|| SLOT_COLORS[tank.id % SLOT_COLORS.len()]);
            let center = position(tank.id).unwrap_or(tank.pose.position);
            let y = (center.y - 0.55 * snapshot.scale()).max(10.0) - 9.0;
            Some(NameTag {
                name,
                rgb,
                center: Point::new(origin.x + center.x, origin.y + y),
                opacity,
            })
        })
    }

    pub fn round_summary(&self, snapshot: &RenderSnapshot) -> Option<RoundSummary> {
        if self.round_start?.0 != snapshot.round_number() || !snapshot.phase().frozen() {
            return None;
        }
        let alive: Vec<_> = snapshot.tanks().iter().filter(|tank| tank.alive).collect();
        if alive.is_empty() {
            return Some(RoundSummary::Draw);
        }
        if alive.len() == 1 {
            return Some(RoundSummary::Winner(alive[0].id));
        }
        if let Some(first_team) = snapshot.team_of(alive[0].id) {
            if alive
                .iter()
                .all(|t| snapshot.team_of(t.id) == Some(first_team))
            {
                return Some(RoundSummary::Winner(alive[0].id));
            }
        }
        None
    }

    fn tag_opacity(&self, snapshot: &RenderSnapshot) -> u8 {
        let Some((round, start)) = self.round_start else {
            return 0;
        };
        if round != snapshot.round_number() || snapshot.tick() < start {
            return 0;
        }
        let elapsed = snapshot.tick() - start;
        let fade_steps = elapsed.saturating_sub(49);
        let remaining = 10_u64.saturating_sub(fade_steps);
        ((remaining * 255 + 5) / 10) as u8
    }

    fn winner_label(&self, id: TankId) -> String {
        if let Some(ref teams) = self.active_custom_teams {
            if let Some(&tid) = teams.get(id) {
                return format!("{}获胜", team_name_cn(tid));
            }
        }
        if self.active_team_2v2 {
            if id < 2 {
                "红队获胜".to_string()
            } else {
                "蓝队获胜".to_string()
            }
        } else {
            let name = self
                .active_names
                .get(id)
                .map(String::as_str)
                .unwrap_or("玩家");
            format!("{name} 获胜")
        }
    }
}

/// 扫描 `sample_replays/` 目录中的 `.ttrep` 回放文件。
pub fn scan_sample_replays() -> Vec<ReplayEntry> {
    let mut dirs = Vec::new();
    dirs.push(PathBuf::from("sample_replays"));
    dirs.push(PathBuf::from("tank-trouble-rust/sample_replays"));
    dirs.push(PathBuf::from("../sample_replays"));
    dirs.push(PathBuf::from("../../sample_replays"));
    if let Ok(exe) = env::current_exe() {
        for depth in 1..=4 {
            if let Some(anc) = exe.ancestors().nth(depth) {
                dirs.push(anc.join("sample_replays"));
            }
        }
    }

    let Some(dir) = dirs.into_iter().find(|p| p.is_dir()) else {
        return Vec::new();
    };
    let Ok(read_dir) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let path = item.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ttrep"))
        {
            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("replay.ttrep")
                .to_string();
            let size_bytes = item.metadata().map(|m| m.len()).unwrap_or(0);
            let display_title = prettify_replay_name(&filename);
            entries.push(ReplayEntry {
                filename,
                display_title,
                path,
                size_bytes,
            });
        }
    }
    entries.sort_by(|a, b| a.filename.cmp(&b.filename));
    entries
}

fn prettify_replay_name(filename: &str) -> String {
    match filename {
        "01_master_vs_laika.ttrep" => "01 · Master4399 对决 Laika 精选".to_string(),
        "02_three_way_melee.ttrep" => "02 · 三方混战争霸赛".to_string(),
        "03_special_weapons_clash.ttrep" => "03 · 全特殊武器乱斗高光".to_string(),
        other => other.strip_suffix(".ttrep").unwrap_or(other).to_string(),
    }
}

// ============================================================================
// Dynamic Lazy Glyph Cache in MenuFont (Regular + Bold, arbitrary Unicode!)
// ============================================================================

struct Glyph {
    path: Option<SkiaPath>,
    advance: f32,
}

/// 动态按需矢量字形缓存：保留原始字体字节，首次遇到任意中/英文/符号自动解析并缓存。
pub struct MenuFont {
    regular_data: Vec<u8>,
    bold_data: Option<Vec<u8>>,
    glyphs: HashMap<(char, bool), Glyph>,
}

impl MenuFont {
    pub fn load() -> Option<Self> {
        let mut regular_candidates = Vec::new();
        let mut bold_candidates = Vec::new();
        if let Some(windows) = env::var_os("WINDIR") {
            let fonts = PathBuf::from(windows).join("Fonts");
            regular_candidates.extend(["msyh.ttc", "msyhbd.ttc", "simhei.ttf", "simsun.ttc"].map(|f| fonts.join(f)));
            bold_candidates.extend(["msyhbd.ttc", "simhei.ttf", "msyh.ttc"].map(|f| fonts.join(f)));
        }
        regular_candidates.extend([
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"),
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        ]);
        bold_candidates.extend([
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        ]);

        let load_valid = |paths: Vec<PathBuf>| -> Option<Vec<u8>> {
            paths.into_iter().find_map(|path| {
                let data = fs::read(path).ok()?;
                Face::parse(&data, 0).ok()?;
                Some(data)
            })
        };

        let regular = load_valid(regular_candidates)?;
        let bold = load_valid(bold_candidates);
        Self::from_bytes(regular, bold)
    }

    pub fn from_bytes(regular_data: Vec<u8>, bold_data: Option<Vec<u8>>) -> Option<Self> {
        Face::parse(&regular_data, 0).ok()?;
        let valid_bold = bold_data.filter(|d| Face::parse(d, 0).is_ok());
        Some(Self {
            regular_data,
            bold_data: valid_bold,
            glyphs: HashMap::with_capacity(256),
        })
    }

    fn ensure_chars(&mut self, text: &str, bold: bool) {
        let effective_bold = bold && self.bold_data.is_some();
        if text.chars().all(|ch| self.glyphs.contains_key(&(ch, effective_bold))) {
            return;
        }
        let data = if effective_bold {
            self.bold_data.as_deref().unwrap_or(&self.regular_data)
        } else {
            &self.regular_data
        };
        let Ok(face) = Face::parse(data, 0) else {
            return;
        };
        let unit = 1.0 / f32::from(face.units_per_em());
        for ch in text.chars() {
            if self.glyphs.contains_key(&(ch, effective_bold)) {
                continue;
            }
            let glyph = if let Some(gid) = face.glyph_index(ch) {
                let mut outline = GlyphOutline(PathBuilder::new());
                face.outline_glyph(gid, &mut outline);
                let path = outline
                    .0
                    .finish()
                    .and_then(|p| p.transform(Transform::from_scale(unit, -unit)));
                let advance = f32::from(face.glyph_hor_advance(gid).unwrap_or(0)) * unit;
                Glyph { path, advance }
            } else {
                Glyph {
                    path: None,
                    advance: 0.45,
                }
            };
            self.glyphs.insert((ch, effective_bold), glyph);
        }
    }

    pub fn measure(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        let effective_bold = bold && self.bold_data.is_some();
        self.ensure_chars(text, effective_bold);
        text.chars()
            .filter_map(|ch| self.glyphs.get(&(ch, effective_bold)))
            .map(|g| g.advance * size)
            .sum()
    }

    fn draw_run(
        &mut self,
        pixmap: &mut Pixmap,
        base_transform: Transform,
        (mut x, baseline_y): (f32, f32),
        size: f32,
        bold: bool,
        text: &str,
        rgb: u32,
        opacity: u8,
    ) {
        if text.is_empty() || opacity == 0 {
            return;
        }
        let effective_bold = bold && self.bold_data.is_some();
        self.ensure_chars(text, effective_bold);
        let p = paint(rgb, opacity);
        for ch in text.chars() {
            let Some(glyph) = self.glyphs.get(&(ch, effective_bold)) else {
                continue;
            };
            if let Some(outline) = &glyph.path {
                let t = base_transform
                    .pre_concat(Transform::from_row(size, 0.0, 0.0, size, x, baseline_y));
                pixmap.fill_path(outline, &p, FillRule::Winding, t, None);
            }
            x += glyph.advance * size;
        }
    }

    fn text_path(&mut self, text: &str, size: f32, bold: bool) -> Option<SkiaPath> {
        let effective_bold = bold && self.bold_data.is_some();
        self.ensure_chars(text, effective_bold);
        let mut path = PathBuilder::new();
        let mut x = 0.0;
        for ch in text.chars() {
            if let Some(glyph) = self.glyphs.get(&(ch, effective_bold)) {
                if let Some(outline) = &glyph.path {
                    let transform = Transform::from_row(size, 0.0, 0.0, size, x, 0.0);
                    if let Some(transformed) = outline.clone().transform(transform) {
                        path.push_path(&transformed);
                    }
                }
                x += size * glyph.advance;
            }
        }
        path.finish()
    }
}

struct GlyphOutline(PathBuilder);

impl OutlineBuilder for GlyphOutline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

// ============================================================================
// Pure-4399 Light Arcade Palette & Responsive Geometry
// ============================================================================

const VEIL_BG: u32 = 0x0F141E;
const CARD_WHITE: u32 = 0xFFFFFF;
const SURFACE_GRAY: u32 = 0xF6F7F9;
const SURFACE_HOVER: u32 = 0xEEF2F7;
const SURFACE_MUTED: u32 = 0xEEF1F5;
const BORDER_LIGHT: u32 = 0xE2E8F0;
const BORDER_MED: u32 = 0xCBD5E1;
const BORDER_STRONG: u32 = 0x2B2B2B;
const BORDER_HOVER: u32 = 0x94A3B8;
const TEXT_PRIMARY: u32 = 0x1D2433;
const TEXT_SECONDARY: u32 = 0x5A667A;
const TEXT_SUBTLE: u32 = 0x8693A8;
const RED_4399: u32 = 0xE61919;
const RED_HOVER: u32 = 0xCC1414;
const RED_DARK: u32 = 0xB81111;
const RED_TINT: u32 = 0xFFF4F3;
const RED_SOFT_BORDER: u32 = 0xF5B5B2;
const BLUE_4399: u32 = 0x1A53FF;
const BLUE_HOVER: u32 = 0x1445DB;
const BLUE_DARK: u32 = 0x123DCC;
const BLUE_TINT: u32 = 0xF2F6FF;
const BLUE_SOFT_BORDER: u32 = 0xA8C2FF;
const ORANGE_BRAWL: u32 = 0xE66A00;
const ORANGE_HOVER: u32 = 0xCF5E00;
const ORANGE_DARK: u32 = 0xB85200;
const ORANGE_TINT: u32 = 0xFFF5EB;
const DARK_PILL: u32 = 0x1D2433;
const DARK_HOVER: u32 = 0x2B354A;
const GREEN_OK: u32 = 0x15803D;

#[derive(Clone, Copy, Debug)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Area {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    fn center(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    fn inset(self, dx: f32, dy: f32) -> Self {
        Self::new(
            self.x + dx,
            self.y + dy,
            (self.w - 2.0 * dx).max(0.0),
            (self.h - 2.0 * dy).max(0.0),
        )
    }
}

// Logical modal dimensions: 760 x 540
const MODAL_W: f32 = 760.0;
const MODAL_H: f32 = 540.0;
const MODAL_CARD: Area = Area::new(0.0, 0.0, MODAL_W, MODAL_H);
const MODAL_HEADER: Area = Area::new(0.0, 0.0, MODAL_W, 54.0);
const MODAL_CLOSE: Area = Area::new(672.0, 12.0, 74.0, 30.0);

fn modal_tab_rect(idx: usize) -> Area {
    const XS: [f32; 4] = [224.0, 324.0, 430.0, 530.0];
    const WS: [f32; 4] = [94.0, 100.0, 94.0, 94.0];
    Area::new(XS[idx], 12.0, WS[idx], 30.0)
}

// Tab 1: 1v1 Duel
fn duel_bot_card(idx: usize) -> Area {
    let col = (idx % 3) as f32;
    let row = (idx / 3) as f32;
    Area::new(20.0 + col * 244.0, 114.0 + row * 120.0, 232.0, 108.0)
}
const DUEL_HINT_CARD: Area = Area::new(20.0 + 2.0 * 244.0, 114.0 + 120.0, 232.0, 108.0);
const DUEL_OPTIONS_BAR: Area = Area::new(20.0, 360.0, 720.0, 54.0);
const DUEL_RULE_CLASSIC: Area = Area::new(32.0, 371.0, 140.0, 32.0);
const DUEL_RULE_BRAWL: Area = Area::new(180.0, 371.0, 172.0, 32.0);
const DUEL_LARGE_MAZE: Area = Area::new(576.0, 371.0, 152.0, 32.0);
const DUEL_START_BTN: Area = Area::new(20.0, 438.0, 196.0, 44.0);
const RESUME_BTN: Area = Area::new(226.0, 438.0, 142.0, 44.0);

// Tab 2: Multi / Brawl (2..=16 players + 3-way FFA / 2v2 / Custom Teams)
const MULTI_MODE_FFA: Area = Area::new(20.0, 61.0, 84.0, 28.0);
const MULTI_MODE_2V2: Area = Area::new(108.0, 61.0, 78.0, 28.0);
const MULTI_MODE_CUSTOM: Area = Area::new(190.0, 61.0, 94.0, 28.0);
const MULTI_ADD_BTN: Area = Area::new(290.0, 61.0, 58.0, 28.0);
const MULTI_DEL_BTN: Area = Area::new(352.0, 61.0, 58.0, 28.0);
const MULTI_ADD4_BTN: Area = Area::new(414.0, 61.0, 38.0, 28.0);
const MULTI_BRAWL_CHK: Area = Area::new(458.0, 61.0, 96.0, 28.0);
const MULTI_MAZE_CHK: Area = Area::new(558.0, 61.0, 118.0, 28.0);
const MULTI_COUNT_PILL: Area = Area::new(680.0, 61.0, 60.0, 28.0);

fn multi_slot_card(slot_idx: usize, total_players: usize) -> Area {
    if total_players <= 6 {
        // 3 columns × 2 rows (spacious)
        let col = (slot_idx % 3) as f32;
        let row = (slot_idx / 3) as f32;
        Area::new(20.0 + col * 244.0, 96.0 + row * 82.0, 232.0, 72.0)
    } else if total_players <= 12 {
        // 4 columns × 3 rows (compact)
        let col = (slot_idx % 4) as f32;
        let row = (slot_idx / 4) as f32;
        Area::new(20.0 + col * 182.0, 96.0 + row * 54.0, 174.0, 48.0)
    } else {
        // 4 columns × 4 rows (ultra-crisp 13..=16)
        let col = (slot_idx % 4) as f32;
        let row = (slot_idx / 4) as f32;
        Area::new(20.0 + col * 182.0, 96.0 + row * 41.0, 174.0, 36.0)
    }
}

fn multi_slot_team_pill(slot_idx: usize, total_players: usize) -> Area {
    let card = multi_slot_card(slot_idx, total_players);
    if total_players <= 6 {
        Area::new(card.x + card.w - 64.0, card.y + 10.0, 54.0, 22.0)
    } else if total_players <= 12 {
        Area::new(card.x + card.w - 50.0, card.y + 6.0, 44.0, 20.0)
    } else {
        Area::new(card.x + card.w - 48.0, card.y + 6.0, 42.0, 24.0)
    }
}

fn multi_p1_remove_pill(total_players: usize) -> Area {
    let card = multi_slot_card(0, total_players);
    if total_players <= 6 {
        Area::new(card.x + card.w - 52.0, card.y + 42.0, 44.0, 20.0)
    } else if total_players <= 12 {
        Area::new(card.x + card.w - 46.0, card.y + 26.0, 40.0, 17.0)
    } else {
        Area::new(card.x + card.w - 76.0, card.y + 7.0, 24.0, 22.0)
    }
}

const MULTI_PRESET_BAR: Area = Area::new(20.0, 262.0, 720.0, 64.0);
const MULTI_PRESETS: [(HitTarget, Area); 8] = [
    // Row 1: Classic & Team favorites
    (HitTarget::MultiPreset2pLocal, Area::new(108.0, 268.0, 150.0, 24.0)),
    (HitTarget::MultiPreset4pAllstar, Area::new(265.0, 268.0, 150.0, 24.0)),
    (HitTarget::MultiPreset2v2Elite, Area::new(422.0, 268.0, 150.0, 24.0)),
    (HitTarget::MultiPreset3v3Large, Area::new(579.0, 268.0, 150.0, 24.0)),
    // Row 2: Custom Teams & 16-Player Epic presets
    (HitTarget::MultiPreset1v3Boss, Area::new(108.0, 296.0, 150.0, 24.0)),
    (HitTarget::MultiPreset4v4Legion, Area::new(265.0, 296.0, 150.0, 24.0)),
    (HitTarget::MultiPreset8v8Epic, Area::new(422.0, 296.0, 150.0, 24.0)),
    (HitTarget::MultiPreset16pFfa, Area::new(579.0, 296.0, 150.0, 24.0)),
];

const SANDBOX_BAR: Area = Area::new(20.0, 332.0, 720.0, 96.0);
const SANDBOX_PILLS: [(HitTarget, Area); 10] = [
    (HitTarget::SandboxWeapon(WeaponKind::DeathRay), Area::new(32.0, 360.0, 132.0, 26.0)),
    (HitTarget::SandboxWeapon(WeaponKind::Laser), Area::new(173.0, 360.0, 132.0, 26.0)),
    (HitTarget::SandboxWeapon(WeaponKind::Frag), Area::new(314.0, 360.0, 132.0, 26.0)),
    (HitTarget::SandboxWeapon(WeaponKind::Gatling), Area::new(455.0, 360.0, 132.0, 26.0)),
    (HitTarget::SandboxWeapon(WeaponKind::Homing), Area::new(596.0, 360.0, 132.0, 26.0)),
    (HitTarget::SandboxWeapon(WeaponKind::RcMissile), Area::new(32.0, 392.0, 132.0, 26.0)),
    (HitTarget::SandboxWeapon(WeaponKind::Mine), Area::new(173.0, 392.0, 132.0, 26.0)),
    (HitTarget::SandboxEquip(EquipmentKind::Shield), Area::new(314.0, 392.0, 132.0, 26.0)),
    (HitTarget::SandboxEquip(EquipmentKind::ElToro), Area::new(455.0, 392.0, 132.0, 26.0)),
    (HitTarget::SandboxCrate, Area::new(596.0, 392.0, 132.0, 26.0)),
];

// Tab 3: Settings
const SET_LEFT_CARD: Area = Area::new(20.0, 68.0, 290.0, 358.0);
const SET_RIGHT_CARD: Area = Area::new(324.0, 68.0, 416.0, 358.0);
const SET_ALL_WEAPONS: Area = Area::new(206.0, 76.0, 92.0, 26.0);
const SET_BULLETS_Y: f32 = 112.0;
const SET_CRATES_Y: f32 = 150.0;
const SET_SMOOTH_SWITCH: Area = Area::new(338.0, 244.0, 190.0, 32.0);
const SET_RANDOM_SWITCH: Area = Area::new(536.0, 244.0, 190.0, 32.0);
const SET_TRAILS_BTN: Area = Area::new(338.0, 346.0, 122.0, 32.0);
const SET_HUD_BTN: Area = Area::new(468.0, 346.0, 132.0, 32.0);
const SET_AUDIO_BTN: Area = Area::new(608.0, 346.0, 118.0, 32.0);
const SET_DEFAULTS_BTN: Area = Area::new(20.0, 444.0, 118.0, 38.0);
const SET_APPLY_BTN: Area = Area::new(584.0, 444.0, 156.0, 38.0);

fn setting_weapon_row(idx: usize) -> Area {
    Area::new(32.0, 114.0 + idx as f32 * 43.0, 266.0, 36.0)
}

fn setting_stepper_btn(y: f32, delta: i8) -> Area {
    Area::new(if delta < 0 { 616.0 } else { 694.0 }, y, 32.0, 28.0)
}

fn setting_crate_speed_pill(idx: usize) -> Area {
    Area::new(338.0 + idx as f32 * 78.0, 204.0, 72.0, 28.0)
}

fn setting_pacing_pill(idx: usize) -> Area {
    Area::new(338.0 + idx as f32 * 78.0, 304.0, 72.0, 28.0)
}

// Tab 4: Replay Workshop
const REPLAY_REFRESH_BTN: Area = Area::new(642.0, 68.0, 98.0, 28.0);
const REPLAY_EXIT_BTN: Area = Area::new(524.0, 68.0, 110.0, 28.0);

fn replay_card(idx: usize) -> Area {
    Area::new(20.0, 114.0 + idx as f32 * 60.0, 720.0, 52.0)
}

struct ModalLayout {
    scale: f32,
    origin_x: f32,
    origin_y: f32,
    card_win: Area,
}

impl ModalLayout {
    fn for_window(size: (usize, usize)) -> Self {
        let w = size.0.max(1) as f32;
        let h = size.1.max(1) as f32;
        let sx = (w - 48.0) / MODAL_W;
        let sy = (h - 44.0) / MODAL_H;
        // Per-Monitor V2 DPI 窗口使用物理像素；放开高分屏缩放上限，确保 1080p/2K/4K 菜单字体均清晰舒适。
        let scale = sx.min(sy).clamp(0.62, 2.60);
        let cw = MODAL_W * scale;
        let ch = MODAL_H * scale;
        let ox = ((w - cw) * 0.5).round();
        let oy = ((h - ch) * 0.5).round();
        Self {
            scale,
            origin_x: ox,
            origin_y: oy,
            card_win: Area::new(ox, oy, cw, ch),
        }
    }

    fn transform(&self) -> Transform {
        Transform::from_row(self.scale, 0.0, 0.0, self.scale, self.origin_x, self.origin_y)
    }

    fn to_local(&self, mx: f32, my: f32) -> (f32, f32) {
        ((mx - self.origin_x) / self.scale, (my - self.origin_y) / self.scale)
    }
}

struct RailLayout {
    scale: f32,
    x: f32,
    top_y: f32,
    w: f32,
    btn_h: f32,
    gap: f32,
    in_replay: bool,
}

impl RailLayout {
    fn for_window(size: (usize, usize), in_replay: bool) -> Self {
        let w = size.0.max(1) as f32;
        let h = size.1.max(1) as f32;
        let scale = (h / 660.0).clamp(0.85, 2.40);
        let rail_w = (96.0 * scale).round();
        let btn_h = (34.0 * scale).round();
        let gap = (6.0 * scale).round();
        let margin_r = (10.0 * scale).round();
        let top_y = (12.0 * scale).round();
        Self {
            scale,
            x: (w - rail_w - margin_r).max(4.0),
            top_y,
            w: rail_w,
            btn_h,
            gap,
            in_replay,
        }
    }

    fn buttons(&self) -> Vec<(HitTarget, Area)> {
        let mut items = vec![
            HitTarget::RailMenu,
            HitTarget::RailQuickDuel,
            HitTarget::RailRestart,
            HitTarget::RailBrawl,
            HitTarget::RailCrate,
            HitTarget::RailAudio,
            HitTarget::RailPacing,
            HitTarget::RailSettings,
        ];
        if self.in_replay {
            items.push(HitTarget::RailExitReplay);
        }
        items
            .into_iter()
            .enumerate()
            .map(|(i, target)| {
                let y = self.top_y + i as f32 * (self.btn_h + self.gap);
                (target, Area::new(self.x, y, self.w, self.btn_h))
            })
            .collect()
    }
}

// ============================================================================
// Pure CPU Painter: Light Arcade Right Side-Rail + 4-Tab Floating Overlay Modal
// ============================================================================

pub struct MenuPainter<'a> {
    pixmap: &'a mut Pixmap,
    font: &'a mut MenuFont,
    transform: Transform,
}

impl<'a> MenuPainter<'a> {
    pub fn new(pixmap: &'a mut Pixmap, font: &'a mut MenuFont, transform: Transform) -> Self {
        Self {
            pixmap,
            font,
            transform,
        }
    }

    pub fn draw_name_tags(
        &mut self,
        state: &MenuOverlayState,
        snapshot: &RenderSnapshot,
        origin: Point,
        position: impl Fn(TankId) -> Option<Point>,
    ) {
        for tag in state.name_tags(snapshot, origin, position) {
            let Some(text) = self.font.text_path(&tag.name, 17.0, true) else {
                continue;
            };
            let x = tag.center.x as f32;
            let y = tag.center.y as f32;
            let transform = self.text_transform(&text, (x, y), true);
            self.pixmap.stroke_path(
                &text,
                &paint(0xFFFFFF, tag.opacity),
                &Stroke {
                    width: 2.6,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                },
                transform,
                None,
            );
            self.pixmap.fill_path(
                &text,
                &paint(tag.rgb, tag.opacity),
                FillRule::Winding,
                transform,
                None,
            );
        }
    }

    pub fn draw_round_summary(&mut self, state: &MenuOverlayState, snapshot: &RenderSnapshot) {
        if state.pauses_battle() {
            return;
        }
        let mut mark = PathBuilder::new();
        let (label, highlight) = match state.round_summary(snapshot) {
            Some(RoundSummary::Winner(id)) => {
                trace_line(&mut mark, &[(-5.0, 0.0), (-1.5, 4.0), (6.0, -5.0)]);
                (state.winner_label(id), RED_4399)
            }
            Some(RoundSummary::Draw) => {
                trace_line(&mut mark, &[(-5.0, -2.5), (5.0, -2.5)]);
                trace_line(&mut mark, &[(-5.0, 2.5), (5.0, 2.5)]);
                ("平局".to_string(), TEXT_SECONDARY)
            }
            None => return,
        };
        let banner = Area::new(226.0, 56.0, 240.0, 44.0);
        let badge = Area::new(banner.x + 10.0, banner.y + 8.0, 28.0, 28.0);
        self.rounded_shadow(banner, 9.0, 0.0, 3.0, 36);
        self.rounded_box(banner, 9.0, CARD_WHITE, 246, highlight, 1.8);
        self.rounded_box(badge, 6.0, highlight, 255, highlight, 1.0);
        self.stroke_symbol(mark, badge.center(), CARD_WHITE, 2.0);
        self.text_centered(
            (banner.center().0 + 18.0, banner.center().1),
            18.0,
            true,
            &label,
            TEXT_PRIMARY,
        );
    }

    /// 在窗口像素坐标系中绘制常驻右侧快捷操作栏 + 4 标签页悬浮弹窗。
    pub fn draw_window_ui(&mut self, state: &MenuOverlayState, window_size: (usize, usize)) {
        let prev_transform = self.transform;
        self.transform = Transform::identity();
        if state.menu_open {
            // Full-window translucent dark veil (NEVER squishes arena!)
            self.fill(
                Area::new(0.0, 0.0, window_size.0 as f32, window_size.1 as f32),
                VEIL_BG,
                108,
            );
        }
        self.draw_right_rail(state, window_size);
        if state.menu_open {
            self.draw_floating_modal(state, window_size);
        }
        self.transform = prev_transform;
    }

    fn draw_right_rail(&mut self, state: &MenuOverlayState, window_size: (usize, usize)) {
        let rail = RailLayout::for_window(window_size, state.runtime.in_replay);
        let font_sz = (14.5 * rail.scale).round().max(12.0);
        let radius = (7.0 * rail.scale).max(4.0);

        for (target, area) in rail.buttons() {
            let hovered = state.hovered == Some(target);
            let (label, bg, border, text_color, bold) = match target {
                HitTarget::RailMenu => {
                    if state.menu_open {
                        (
                            "关闭",
                            if hovered { DARK_HOVER } else { DARK_PILL },
                            0x101521,
                            CARD_WHITE,
                            true,
                        )
                    } else {
                        (
                            "菜单",
                            if hovered { RED_HOVER } else { RED_4399 },
                            RED_DARK,
                            CARD_WHITE,
                            true,
                        )
                    }
                }
                HitTarget::RailQuickDuel => (
                    "1v1选敌",
                    if hovered { DARK_HOVER } else { DARK_PILL },
                    0x101521,
                    CARD_WHITE,
                    true,
                ),
                HitTarget::RailRestart => (
                    "重开",
                    if hovered { BLUE_HOVER } else { BLUE_4399 },
                    BLUE_DARK,
                    CARD_WHITE,
                    true,
                ),
                HitTarget::RailBrawl => {
                    if state.runtime.brawl_active {
                        (
                            "乱斗:开",
                            if hovered { ORANGE_HOVER } else { ORANGE_BRAWL },
                            ORANGE_DARK,
                            CARD_WHITE,
                            true,
                        )
                    } else {
                        (
                            "乱斗",
                            if hovered { SURFACE_HOVER } else { CARD_WHITE },
                            if hovered { BORDER_HOVER } else { BORDER_MED },
                            TEXT_PRIMARY,
                            true,
                        )
                    }
                }
                HitTarget::RailCrate => (
                    "刷箱",
                    if hovered { SURFACE_HOVER } else { CARD_WHITE },
                    if hovered { BORDER_HOVER } else { BORDER_MED },
                    TEXT_PRIMARY,
                    true,
                ),
                HitTarget::RailAudio => {
                    let lbl = if state.runtime.audio_muted {
                        "音效:关"
                    } else {
                        "音效:开"
                    };
                    (
                        lbl,
                        if hovered {
                            SURFACE_HOVER
                        } else if state.runtime.audio_muted {
                            SURFACE_MUTED
                        } else {
                            CARD_WHITE
                        },
                        if hovered { BORDER_HOVER } else { BORDER_MED },
                        if state.runtime.audio_muted {
                            TEXT_SECONDARY
                        } else {
                            TEXT_PRIMARY
                        },
                        true,
                    )
                }
                HitTarget::RailPacing => (
                    state.runtime.pacing_short,
                    if hovered { SURFACE_HOVER } else { CARD_WHITE },
                    if hovered { BORDER_HOVER } else { BORDER_MED },
                    TEXT_PRIMARY,
                    true,
                ),
                HitTarget::RailSettings => (
                    "设置",
                    if hovered { SURFACE_HOVER } else { CARD_WHITE },
                    if hovered { BORDER_HOVER } else { BORDER_MED },
                    TEXT_PRIMARY,
                    true,
                ),
                HitTarget::RailExitReplay => (
                    "退出回放",
                    if hovered { RED_HOVER } else { RED_TINT },
                    RED_4399,
                    if hovered { CARD_WHITE } else { RED_4399 },
                    true,
                ),
                _ => continue,
            };

            let alpha = if bg == CARD_WHITE { 236 } else { 250 };
            self.rounded_shadow(area, radius, 0.0, 2.0 * rail.scale, 24);
            self.rounded_box(area, radius, bg, alpha, border, 1.2);
            self.text_centered(area.center(), font_sz, bold, label, text_color);
        }
    }

    fn draw_floating_modal(&mut self, state: &MenuOverlayState, window_size: (usize, usize)) {
        let layout = ModalLayout::for_window(window_size);
        self.transform = layout.transform();

        // 2. Crisp Light Arcade Card + drop shadow
        self.rounded_shadow(MODAL_CARD, 12.0, 0.0, 10.0, 48);
        self.rounded_shadow(MODAL_CARD, 12.0, 0.0, 3.0, 28);
        self.rounded_box(MODAL_CARD, 12.0, CARD_WHITE, 252, BORDER_STRONG, 1.8);

        // 3. Top Header Bar
        self.rounded_top_bar(MODAL_HEADER, 11.0, SURFACE_GRAY);
        self.fill(Area::new(1.0, 53.5, MODAL_W - 2.0, 1.2), BORDER_LIGHT, 255);

        // Brand badge + title
        let badge = Area::new(14.0, 14.0, 46.0, 26.0);
        self.rounded_box(badge, 5.0, RED_4399, 255, RED_4399, 0.5);
        self.text_centered(badge.center(), 13.5, true, "4399", CARD_WHITE);
        self.text_left((68.0, 27.0), 16.0, true, "坦克动荡 · 桌面端", TEXT_PRIMARY);

        // 4 Tab Pills
        for (idx, &tab) in MenuTab::ALL.iter().enumerate() {
            let rect = modal_tab_rect(idx);
            let active = state.active_tab == tab;
            let hovered = state.hovered == Some(HitTarget::Tab(tab));
            let (bg, border, fg) = if active {
                (DARK_PILL, DARK_PILL, CARD_WHITE)
            } else if hovered {
                (SURFACE_HOVER, BORDER_HOVER, TEXT_PRIMARY)
            } else {
                (CARD_WHITE, BORDER_MED, TEXT_PRIMARY)
            };
            self.rounded_box(rect, 6.0, bg, 255, border, 1.1);
            self.text_centered(rect.center(), 14.0, true, tab.label(), fg);
        }

        // Close × button
        let close_hover = state.hovered == Some(HitTarget::CloseModal);
        self.rounded_box(
            MODAL_CLOSE,
            6.0,
            if close_hover { RED_TINT } else { CARD_WHITE },
            255,
            if close_hover { RED_4399 } else { BORDER_MED },
            1.1,
        );
        self.text_centered(
            MODAL_CLOSE.center(),
            13.5,
            true,
            "× 关闭",
            if close_hover { RED_4399 } else { TEXT_PRIMARY },
        );

        // 4. Tab Body
        match state.active_tab {
            MenuTab::Duel => self.draw_tab_duel(state),
            MenuTab::Multi => self.draw_tab_multi(state),
            MenuTab::Settings => self.draw_tab_settings(state),
            MenuTab::Replay => self.draw_tab_replay(state),
        }

        // Footer keyboard shortcut strip inside modal bottom
        self.fill(Area::new(20.0, 502.0, 720.0, 1.0), BORDER_LIGHT, 255);
        self.text_left(
            (20.0, 521.0),
            12.2,
            false,
            "快捷键：1-4 切页 · Enter 开始 · Esc/M 收起 · R 重开 · B 乱斗 · C 刷箱 · U 静音 · F4 帧率",
            TEXT_SUBTLE,
        );
    }

    // ------------------------------------------------------------------------
    // Tab 1: 原版 1v1
    // ------------------------------------------------------------------------
    fn draw_tab_duel(&mut self, state: &MenuOverlayState) {
        self.text_left((20.0, 78.0), 18.0, true, "选择你的 1v1 对手", TEXT_PRIMARY);
        self.text_left(
            (20.0, 100.0),
            13.0,
            false,
            "Laika 原生秒开 · Master4399 / Sniper / Rusher / Trapper 后台异步独立进程对战",
            TEXT_SECONDARY,
        );

        for (idx, &bot) in BotKind::ALL.iter().enumerate() {
            let area = duel_bot_card(idx);
            let selected = state.duel_bot == bot;
            let hovered = state.hovered == Some(HitTarget::DuelBot(idx));
            let (bg, border, sw) = if selected {
                (RED_TINT, RED_4399, 2.0)
            } else if hovered {
                (SURFACE_HOVER, BORDER_HOVER, 1.4)
            } else {
                (SURFACE_GRAY, BORDER_LIGHT, 1.2)
            };
            self.rounded_box(area, 9.0, bg, 255, border, sw);

            // Color dot + Bot Name
            self.circle((area.x + 18.0, area.y + 22.0), 5.0, bot.accent_color());
            self.text_left((area.x + 30.0, area.y + 22.0), 16.0, true, bot.name(), TEXT_PRIMARY);

            // Badge pill top-right
            let badge_w = (self.font.measure(bot.badge(), 12.0, true) + 14.0).max(44.0);
            let badge = Area::new(area.x + area.w - badge_w - 10.0, area.y + 11.0, badge_w, 22.0);
            self.rounded_box(
                badge,
                5.0,
                if selected { RED_4399 } else { 0xE9ECEF },
                255,
                if selected { RED_4399 } else { BORDER_MED },
                0.8,
            );
            self.text_centered(
                badge.center(),
                12.0,
                true,
                bot.badge(),
                if selected { CARD_WHITE } else { TEXT_PRIMARY },
            );

            // Subtitle + 2-line desc
            self.text_left((area.x + 13.0, area.y + 49.0), 13.5, true, bot.title(), 0x334155);
            let (l1, l2) = bot.desc_lines();
            self.text_left((area.x + 13.0, area.y + 72.0), 12.5, false, l1, TEXT_SECONDARY);
            self.text_left((area.x + 13.0, area.y + 91.0), 12.5, false, l2, TEXT_SECONDARY);
        }

        // 6th slot info card: Controls & Pure 4399 tips
        self.rounded_box(DUEL_HINT_CARD, 9.0, CARD_WHITE, 255, BORDER_LIGHT, 1.2);
        self.text_left(
            (DUEL_HINT_CARD.x + 14.0, DUEL_HINT_CARD.y + 22.0),
            14.0,
            true,
            "桌面端操作指南",
            TEXT_PRIMARY,
        );
        self.text_left(
            (DUEL_HINT_CARD.x + 14.0, DUEL_HINT_CARD.y + 48.0),
            12.5,
            false,
            "1P: WASD 移动 · 空格/Q 开火",
            TEXT_SECONDARY,
        );
        self.text_left(
            (DUEL_HINT_CARD.x + 14.0, DUEL_HINT_CARD.y + 70.0),
            12.5,
            false,
            "2P: 方向键移动 · M 开火",
            TEXT_SECONDARY,
        );
        self.text_left(
            (DUEL_HINT_CARD.x + 14.0, DUEL_HINT_CARD.y + 92.0),
            12.2,
            true,
            "右侧栏随时一键重开 / 乱斗",
            BLUE_4399,
        );

        // Options row
        self.rounded_box(DUEL_OPTIONS_BAR, 8.0, SURFACE_GRAY, 255, BORDER_LIGHT, 1.1);
        self.draw_toggle_pill(
            DUEL_RULE_CLASSIC,
            "原版经典 1v1",
            !state.duel_brawl,
            RED_4399,
            state.hovered == Some(HitTarget::DuelRuleClassic),
        );
        self.draw_toggle_pill(
            DUEL_RULE_BRAWL,
            "护盾道具乱斗 1v1",
            state.duel_brawl,
            ORANGE_BRAWL,
            state.hovered == Some(HitTarget::DuelRuleBrawl),
        );
        self.draw_checkbox_pill(
            DUEL_LARGE_MAZE,
            "10×7 大迷宫",
            state.duel_large_maze,
            state.hovered == Some(HitTarget::DuelLargeMaze),
        );

        // CTA Row
        self.draw_primary_cta(
            DUEL_START_BTN,
            "开始 1v1 对决",
            state.hovered == Some(HitTarget::DuelStart),
        );
        self.draw_secondary_btn(
            RESUME_BTN,
            "继续当前对局",
            state.hovered == Some(HitTarget::ResumeMatch),
        );

        let rule_s = if state.duel_brawl {
            "护盾道具乱斗"
        } else {
            "经典原版"
        };
        let maze_s = if state.duel_large_maze {
            " · 10×7大迷宫"
        } else {
            ""
        };
        let status = format!("已选：{} · {rule_s}{maze_s}", state.duel_bot.name());
        self.text_left((380.0, 460.0), 13.8, true, &status, TEXT_SECONDARY);
    }

    // ------------------------------------------------------------------------
    // Tab 2: 多人/乱斗 (2..=16人 + 自由混战 / 2v2 / 自定义分队)
    // ------------------------------------------------------------------------
    fn draw_tab_multi(&mut self, state: &MenuOverlayState) {
        self.draw_toggle_pill(
            MULTI_MODE_FFA,
            "自由混战",
            state.multi_mode == MultiMode::Ffa,
            RED_4399,
            state.hovered == Some(HitTarget::MultiModeFfa),
        );
        self.draw_toggle_pill(
            MULTI_MODE_2V2,
            "2v2团队",
            state.multi_mode == MultiMode::Team2v2,
            BLUE_4399,
            state.hovered == Some(HitTarget::MultiMode2v2),
        );
        self.draw_toggle_pill(
            MULTI_MODE_CUSTOM,
            "自定义分队",
            state.multi_mode == MultiMode::CustomTeams,
            0x19A832,
            state.hovered == Some(HitTarget::MultiModeCustom),
        );

        let max_bots = tank_core::MAX_TANKS - 1;
        if state.multi_mode != MultiMode::Team2v2 {
            let can_add = state.multi_bot_slots.len() < max_bots;
            let can_del = state.multi_bot_slots.len() > 1;
            self.draw_small_btn(
                MULTI_ADD_BTN,
                "+ 加人",
                can_add,
                state.hovered == Some(HitTarget::MultiAddBot),
            );
            self.draw_small_btn(
                MULTI_DEL_BTN,
                "- 删人",
                can_del,
                state.hovered == Some(HitTarget::MultiRemoveBot),
            );
            self.draw_small_btn(
                MULTI_ADD4_BTN,
                "+4",
                can_add,
                state.hovered == Some(HitTarget::MultiAddFour),
            );
        }

        let total_players = state.multi_total_players();
        self.draw_checkbox_pill(
            MULTI_BRAWL_CHK,
            "护盾乱斗",
            state.multi_brawl,
            state.hovered == Some(HitTarget::MultiBrawl),
        );
        let maze_label = if total_players >= 13 {
            "14×9超大"
        } else if total_players >= 9 {
            "12×8大迷宫"
        } else {
            "10×7大迷宫"
        };
        self.draw_checkbox_pill(
            MULTI_MAZE_CHK,
            maze_label,
            state.multi_large_maze || total_players >= 9,
            state.hovered == Some(HitTarget::MultiLargeMaze),
        );

        let count_text = if state.multi_mode == MultiMode::CustomTeams {
            let (teams, _) = state.custom_teams_for_count(total_players);
            let ratio = MenuOverlayState::custom_teams_ratio_tag(&teams);
            if ratio.len() <= 5 {
                ratio
            } else {
                format!("{total_players}人")
            }
        } else {
            format!("{total_players}人")
        };
        self.rounded_box(MULTI_COUNT_PILL, 6.0, DARK_PILL, 255, DARK_PILL, 1.0);
        self.text_centered(MULTI_COUNT_PILL.center(), 12.5, true, &count_text, CARD_WHITE);

        // Responsive Roster Grid (<=6: 3x2 spacious, 7..=12: 4x3 compact, 13..=16: 4x4 ultra-crisp)
        let can_rm_p1 = state.can_remove_p1(total_players);
        for slot_idx in 0..total_players {
            let card = multi_slot_card(slot_idx, total_players);
            let is_slot0 = slot_idx == 0;
            let is_p1_human = is_slot0 && state.multi_p1.is_human();
            let bot = if is_slot0 {
                match state.multi_p1 {
                    SlotController::Human(_) => None,
                    SlotController::Bot(b) => Some(b),
                }
            } else {
                Some(
                    state
                        .multi_bot_slots
                        .get(slot_idx - 1)
                        .copied()
                        .unwrap_or(BotKind::Laika),
                )
            };
            let card_hovered = if is_slot0 {
                state.hovered == Some(HitTarget::MultiP1Cycle)
            } else {
                state.hovered == Some(HitTarget::MultiSlotCycle(slot_idx - 1))
            };
            let team_hovered = state.multi_mode == MultiMode::CustomTeams
                && state.hovered == Some(HitTarget::MultiSlotTeamCycle(slot_idx));
            let rm_hovered = is_slot0 && can_rm_p1 && state.hovered == Some(HitTarget::MultiP1Remove);

            let (bg, border, dot_color, role_text, role_bg, role_fg) = match state.multi_mode {
                MultiMode::CustomTeams => {
                    let tid = (state.multi_slot_teams[slot_idx] % 4) as usize;
                    let (t_name, _, t_rgb, t_tint, t_soft, _) = TEAM_META[tid];
                    (
                        if card_hovered { SURFACE_HOVER } else { t_tint },
                        if card_hovered || team_hovered { t_rgb } else { t_soft },
                        t_rgb,
                        t_name,
                        t_rgb,
                        CARD_WHITE,
                    )
                }
                MultiMode::Team2v2 => {
                    if slot_idx < 2 {
                        (
                            if card_hovered { 0xFFECEB } else { RED_TINT },
                            if card_hovered { RED_4399 } else { RED_SOFT_BORDER },
                            RED_4399,
                            if is_p1_human { "红队 主控" } else { "红队 队友" },
                            0xFFE4E2,
                            RED_4399,
                        )
                    } else {
                        (
                            if card_hovered { 0xE6EFFF } else { BLUE_TINT },
                            if card_hovered { BLUE_4399 } else { BLUE_SOFT_BORDER },
                            BLUE_4399,
                            "蓝队 敌方",
                            0xE2ECFF,
                            BLUE_4399,
                        )
                    }
                }
                MultiMode::Ffa => {
                    if is_p1_human {
                        (
                            if card_hovered { 0xFFECEB } else { RED_TINT },
                            if card_hovered { RED_4399 } else { RED_SOFT_BORDER },
                            RED_4399,
                            "人类主控",
                            0xFFE4E2,
                            RED_4399,
                        )
                    } else {
                        (
                            if card_hovered { SURFACE_HOVER } else { SURFACE_GRAY },
                            if card_hovered { RED_4399 } else { BORDER_MED },
                            SLOT_COLORS[slot_idx % SLOT_COLORS.len()],
                            if is_slot0 { "AI 观战" } else { "AI 对手" },
                            0xE9ECEF,
                            TEXT_SECONDARY,
                        )
                    }
                }
            };

            let radius = if total_players <= 6 { 8.0 } else { 6.0 };
            self.rounded_box(card, radius, bg, 255, border, if card_hovered || team_hovered { 1.6 } else { 1.15 });

            if total_players <= 6 {
                self.circle((card.x + 16.0, card.y + 21.0), 5.0, dot_color);
                let title = if let Some(b) = bot {
                    format!("P{} · {}", slot_idx + 1, b.name())
                } else {
                    "P1 · 玩家 1".to_string()
                };
                self.text_left((card.x + 27.0, card.y + 21.0), 14.0, true, &title, TEXT_PRIMARY);

                if state.multi_mode == MultiMode::CustomTeams {
                    let pill = multi_slot_team_pill(slot_idx, total_players);
                    self.rounded_box(pill, 5.0, role_bg, 255, if team_hovered { DARK_PILL } else { role_bg }, if team_hovered { 1.5 } else { 0.6 });
                    self.text_centered(pill.center(), 12.0, true, role_text, role_fg);
                } else {
                    self.draw_inline_badge(card.x + card.w - 68.0, card.y + 11.0, 58.0, 20.0, role_text, role_bg, role_fg);
                }

                let sub = if let Some(b) = bot {
                    if is_slot0 {
                        if state.multi_mode == MultiMode::CustomTeams {
                            "点卡切AI/1P · 点标换队".to_string()
                        } else {
                            format!("{} · 点卡切AI/1P", b.short_name())
                        }
                    } else if state.multi_mode == MultiMode::CustomTeams {
                        format!("{} · 点卡切AI · 点标换队", b.short_name())
                    } else {
                        format!("{} · 点击切换", b.title())
                    }
                } else {
                    "WASD · 点卡切AI观战".to_string()
                };
                self.text_left(
                    (card.x + 12.0, card.y + 51.0),
                    12.0,
                    false,
                    &sub,
                    if is_p1_human { RED_DARK } else { TEXT_SECONDARY },
                );

                if is_slot0 && can_rm_p1 {
                    let rm = multi_p1_remove_pill(total_players);
                    self.rounded_box(
                        rm,
                        4.5,
                        if rm_hovered { RED_4399 } else { CARD_WHITE },
                        255,
                        RED_4399,
                        1.0,
                    );
                    self.text_centered(
                        rm.center(),
                        11.0,
                        true,
                        "删1P",
                        if rm_hovered { CARD_WHITE } else { RED_4399 },
                    );
                }
            } else if total_players <= 12 {
                self.circle((card.x + 11.0, card.y + 16.0), 4.2, dot_color);
                let title = if let Some(b) = bot {
                    format!("B{}:{}", slot_idx + 1, b.short_name())
                } else {
                    "P1·玩家1".to_string()
                };
                self.text_left((card.x + 20.0, card.y + 16.0), 12.5, true, &title, TEXT_PRIMARY);

                if state.multi_mode == MultiMode::CustomTeams {
                    let pill = multi_slot_team_pill(slot_idx, total_players);
                    self.rounded_box(pill, 4.5, role_bg, 255, if team_hovered { DARK_PILL } else { role_bg }, if team_hovered { 1.4 } else { 0.5 });
                    self.text_centered(pill.center(), 11.5, true, role_text, role_fg);
                } else {
                    self.draw_inline_badge(card.x + card.w - 46.0, card.y + 6.0, 40.0, 18.0, if is_p1_human { "主控" } else { "切AI" }, role_bg, role_fg);
                }
                let sub = if is_p1_human {
                    "点卡切AI观战"
                } else if is_slot0 {
                    "点卡切AI/切回1P"
                } else if state.multi_mode == MultiMode::CustomTeams {
                    "点卡切AI · 点标换队"
                } else {
                    "点击循环切换 AI"
                };
                self.text_left((card.x + 10.0, card.y + 36.0), 11.0, false, sub, TEXT_SECONDARY);

                if is_slot0 && can_rm_p1 {
                    let rm = multi_p1_remove_pill(total_players);
                    self.rounded_box(
                        rm,
                        4.0,
                        if rm_hovered { RED_4399 } else { CARD_WHITE },
                        255,
                        RED_4399,
                        0.9,
                    );
                    self.text_centered(
                        rm.center(),
                        10.2,
                        true,
                        "删1P",
                        if rm_hovered { CARD_WHITE } else { RED_4399 },
                    );
                }
            } else {
                // 13..=16 ultra-crisp 1-row cards
                let cy = card.center().1;
                self.circle((card.x + 11.0, cy), 4.0, dot_color);
                let title = if let Some(b) = bot {
                    format!("B{}:{}", slot_idx + 1, b.short_name())
                } else {
                    "P1 玩家1".to_string()
                };
                self.text_left((card.x + 19.0, cy), 12.2, true, &title, TEXT_PRIMARY);

                if is_slot0 && can_rm_p1 {
                    let rm = multi_p1_remove_pill(total_players);
                    self.rounded_box(
                        rm,
                        4.0,
                        if rm_hovered { RED_4399 } else { CARD_WHITE },
                        255,
                        RED_4399,
                        0.9,
                    );
                    self.text_centered(
                        rm.center(),
                        11.5,
                        true,
                        "×",
                        if rm_hovered { CARD_WHITE } else { RED_4399 },
                    );
                }

                if state.multi_mode == MultiMode::CustomTeams {
                    let pill = multi_slot_team_pill(slot_idx, total_players);
                    self.rounded_box(pill, 4.5, role_bg, 255, if team_hovered { DARK_PILL } else { role_bg }, if team_hovered { 1.5 } else { 0.5 });
                    self.text_centered(pill.center(), 11.5, true, role_text, role_fg);
                } else {
                    self.draw_inline_badge(
                        card.x + card.w - 44.0,
                        card.y + 8.0,
                        38.0,
                        20.0,
                        if is_p1_human { "主控" } else { "切AI" },
                        role_bg,
                        role_fg,
                    );
                }
            }
        }

        // Quick Presets Bar (2 clean rows of 4 buttons)
        self.rounded_box(MULTI_PRESET_BAR, 8.0, SURFACE_GRAY, 255, BORDER_LIGHT, 1.1);
        self.text_left((28.0, 280.0), 12.5, true, "经典快捷:", TEXT_PRIMARY);
        self.text_left((28.0, 308.0), 12.5, true, "分队/乱斗:", BLUE_4399);
        let preset_labels = [
            "双人同屏 (2P)",
            "4P全明星",
            "2v2巅峰",
            "3v3大地图",
            "1v3首领 (红1蓝3)",
            "4v4军团 (8P)",
            "8v8史诗 (16P)",
            "16人混战 (FFA)",
        ];
        for ((target, area), label) in MULTI_PRESETS.into_iter().zip(preset_labels) {
            let hovered = state.hovered == Some(target);
            let is_epic = matches!(
                target,
                HitTarget::MultiPreset8v8Epic | HitTarget::MultiPreset16pFfa
            );
            let (bg, border, fg) = if hovered {
                (DARK_PILL, DARK_PILL, CARD_WHITE)
            } else if is_epic {
                (RED_TINT, RED_SOFT_BORDER, RED_DARK)
            } else {
                (CARD_WHITE, BORDER_MED, TEXT_PRIMARY)
            };
            self.rounded_box(area, 5.5, bg, 255, border, 1.0);
            self.text_centered(area.center(), 12.0, true, label, fg);
        }

        // Sandbox Weapon / Equipment Test Strip
        self.rounded_box(SANDBOX_BAR, 8.0, SURFACE_GRAY, 255, BORDER_LIGHT, 1.1);
        self.text_left(
            (32.0, 346.0),
            13.0,
            true,
            "武器 / 装备实时测试 (立即赋予 P1)",
            TEXT_PRIMARY,
        );
        if let Some(ref fb) = state.sandbox_feedback {
            self.text_right((726.0, 346.0), 12.5, true, fb, GREEN_OK);
        } else {
            self.text_right((726.0, 346.0), 12.0, false, "点击按钮立即在当前战局生效", TEXT_SUBTLE);
        }

        let sandbox_labels = [
            ("死光炮", RED_TINT, RED_SOFT_BORDER, RED_DARK),
            ("反射激光", CARD_WHITE, BORDER_MED, TEXT_PRIMARY),
            ("破片", CARD_WHITE, BORDER_MED, TEXT_PRIMARY),
            ("加特林", CARD_WHITE, BORDER_MED, TEXT_PRIMARY),
            ("追踪", CARD_WHITE, BORDER_MED, TEXT_PRIMARY),
            ("遥控", CARD_WHITE, BORDER_MED, TEXT_PRIMARY),
            ("地雷", CARD_WHITE, BORDER_MED, TEXT_PRIMARY),
            ("护盾", BLUE_TINT, BLUE_SOFT_BORDER, BLUE_4399),
            ("蛮牛", ORANGE_TINT, 0xF5BE84, ORANGE_BRAWL),
            ("刷箱", 0xECFDF3, 0x86EFAC, GREEN_OK),
        ];
        for ((target, area), (label, base_bg, base_border, base_fg)) in
            SANDBOX_PILLS.into_iter().zip(sandbox_labels)
        {
            let hovered = state.hovered == Some(target);
            self.rounded_box(
                area,
                6.0,
                if hovered { DARK_PILL } else { base_bg },
                255,
                if hovered { DARK_PILL } else { base_border },
                1.1,
            );
            self.text_centered(
                area.center(),
                13.0,
                true,
                label,
                if hovered { CARD_WHITE } else { base_fg },
            );
        }

        // Bottom CTA
        self.draw_primary_cta(
            DUEL_START_BTN,
            "开始自定义对战",
            state.hovered == Some(HitTarget::MultiStart),
        );
        self.draw_secondary_btn(
            RESUME_BTN,
            "继续当前对局",
            state.hovered == Some(HitTarget::ResumeMatch),
        );

        let (summary, summary_color) = match state.multi_mode {
            MultiMode::CustomTeams => {
                let (teams, has_two) = state.custom_teams_for_count(total_players);
                if !has_two {
                    (
                        "⚠ 当前仅1个阵营，开始时将自动分队（点击队标可改队）".to_string(),
                        ORANGE_BRAWL,
                    )
                } else {
                    let mut counts = [0usize; 4];
                    for &t in &teams {
                        counts[(t % 4) as usize] += 1;
                    }
                    let parts: Vec<String> = counts
                        .iter()
                        .enumerate()
                        .filter(|(_, &c)| c > 0)
                        .map(|(tid, &c)| format!("{}{c}", TEAM_META[tid].1))
                        .collect();
                    let maze_tag = if total_players >= 13 {
                        "14×9超大迷宫"
                    } else if total_players >= 9 {
                        "12×8大迷宫"
                    } else {
                        "10×7大迷宫"
                    };
                    (
                        format!("{total_players}P 自定义分队 · {} · {maze_tag}", parts.join(" vs ")),
                        TEXT_SECONDARY,
                    )
                }
            }
            MultiMode::Team2v2 => (
                "4P 2v2 团队战 · 红2 vs 蓝2 · 10×7大迷宫".to_string(),
                TEXT_SECONDARY,
            ),
            MultiMode::Ffa => {
                let bot_count = total_players - 1;
                let p1_tag = match state.multi_p1 {
                    SlotController::Human(_) => "P1",
                    SlotController::Bot(b) => b.short_name(),
                };
                if total_players <= 5 {
                    let bot_names: Vec<&str> = state
                        .multi_bot_slots
                        .iter()
                        .take(bot_count)
                        .map(|b| b.short_name())
                        .collect();
                    (
                        format!("{total_players}P 自由混战 · {p1_tag} + {}", bot_names.join(" / ")),
                        TEXT_SECONDARY,
                    )
                } else {
                    let maze_tag = if total_players >= 13 {
                        "14×9超大迷宫"
                    } else if total_players >= 9 {
                        "12×8大迷宫"
                    } else {
                        "10×7大迷宫"
                    };
                    let ai_tag = if state.multi_p1.is_human() {
                        format!("P1 + {bot_count} AI")
                    } else {
                        format!("纯 AI {total_players} 机混战")
                    };
                    (
                        format!("{total_players}P 自由混战 · {ai_tag} · {maze_tag}"),
                        TEXT_SECONDARY,
                    )
                }
            }
        };
        self.text_left((378.0, 460.0), 13.0, true, &summary, summary_color);
    }

    // ------------------------------------------------------------------------
    // Tab 3: 对战设置
    // ------------------------------------------------------------------------
    fn draw_tab_settings(&mut self, state: &MenuOverlayState) {
        let prefs = state.preferences;

        // Left Card: Weapon Pool
        self.rounded_box(SET_LEFT_CARD, 9.0, SURFACE_GRAY, 255, BORDER_LIGHT, 1.1);
        self.text_left((34.0, 89.0), 16.0, true, "特殊武器池", TEXT_PRIMARY);

        let all_on = prefs.weapons.iter().all(|&e| e);
        let all_hover = state.hovered == Some(HitTarget::SettingAllWeapons);
        self.rounded_box(
            SET_ALL_WEAPONS,
            5.0,
            if all_hover { DARK_PILL } else { CARD_WHITE },
            255,
            if all_hover { DARK_PILL } else { BORDER_MED },
            1.0,
        );
        self.text_centered(
            SET_ALL_WEAPONS.center(),
            12.5,
            true,
            if all_on { "全部关闭" } else { "全部开启" },
            if all_hover { CARD_WHITE } else { TEXT_PRIMARY },
        );

        for (idx, weapon) in SPECIALS.into_iter().enumerate() {
            let area = setting_weapon_row(idx);
            let enabled = prefs.weapon_enabled(weapon);
            let hovered = state.hovered == Some(HitTarget::SettingWeapon(idx));
            let y = area.center().1;
            self.rounded_box(
                area,
                6.0,
                if hovered {
                    SURFACE_HOVER
                } else if enabled {
                    CARD_WHITE
                } else {
                    SURFACE_MUTED
                },
                255,
                if enabled { BORDER_MED } else { BORDER_LIGHT },
                1.0,
            );
            self.draw_weapon_icon(
                (area.x + 18.0, y),
                weapon,
                if enabled { RED_4399 } else { TEXT_SUBTLE },
            );
            self.text_left(
                (area.x + 38.0, y),
                14.0,
                enabled,
                weapon.name(),
                if enabled { TEXT_PRIMARY } else { TEXT_SUBTLE },
            );
            self.draw_checkbox(
                Area::new(area.x + area.w - 28.0, y - 9.0, 18.0, 18.0),
                enabled,
            );
        }

        // Right Card: Rules, Pacing & Display
        self.rounded_box(SET_RIGHT_CARD, 9.0, SURFACE_GRAY, 255, BORDER_LIGHT, 1.1);
        self.text_left((338.0, 89.0), 16.0, true, "回合规则 · 帧率与音频", TEXT_PRIMARY);

        self.draw_stepper_row(
            SET_BULLETS_Y,
            "普通弹上限",
            prefs.max_bullets(),
            state.hovered == Some(HitTarget::SettingBullets(-1)),
            state.hovered == Some(HitTarget::SettingBullets(1)),
        );
        self.draw_stepper_row(
            SET_CRATES_Y,
            "在场箱子上限",
            prefs.max_crates(),
            state.hovered == Some(HitTarget::SettingCrates(-1)),
            state.hovered == Some(HitTarget::SettingCrates(1)),
        );

        self.text_left((338.0, 191.0), 13.5, true, "箱子刷新间隔", TEXT_SECONDARY);
        for (idx, speed) in CrateSpawnSpeed::CHOICES.into_iter().enumerate() {
            let area = setting_crate_speed_pill(idx);
            let active = prefs.crate_spawn_speed == speed;
            let hovered = state.hovered == Some(HitTarget::SettingCrateSpeed(idx));
            let active_bg = if speed == CrateSpawnSpeed::Brawl {
                ORANGE_BRAWL
            } else {
                RED_4399
            };
            self.draw_toggle_pill(area, speed.label(), active, active_bg, hovered);
        }

        self.draw_switch_row(
            SET_SMOOTH_SWITCH,
            "平滑贴墙碰撞",
            prefs.use_smooth_collision,
            state.hovered == Some(HitTarget::SettingSmoothCollision),
        );
        self.draw_switch_row(
            SET_RANDOM_SWITCH,
            "随机开局装备",
            prefs.random_opening,
            state.hovered == Some(HitTarget::SettingRandomOpening),
        );

        self.text_left((338.0, 291.0), 13.5, true, "渲染帧率 (Pacing)", TEXT_SECONDARY);
        let pacing_labels = ["Auto", "120Hz", "90Hz", "60Hz", "25Hz"];
        for (idx, label) in pacing_labels.into_iter().enumerate() {
            let area = setting_pacing_pill(idx);
            let active = state.runtime.pacing_index == idx;
            let hovered = state.hovered == Some(HitTarget::SettingPacing(idx));
            self.draw_toggle_pill(area, label, active, DARK_PILL, hovered);
        }

        let trails_lbl = if state.runtime.trails_enabled {
            "轨迹: 开"
        } else {
            "轨迹: 关"
        };
        self.draw_toggle_pill(
            SET_TRAILS_BTN,
            trails_lbl,
            state.runtime.trails_enabled,
            BLUE_4399,
            state.hovered == Some(HitTarget::SettingTrails),
        );

        let hud_lbl = format!("名牌: {}", state.runtime.label_mode_short);
        self.draw_toggle_pill(
            SET_HUD_BTN,
            &hud_lbl,
            state.runtime.label_mode_short != "关",
            DARK_PILL,
            state.hovered == Some(HitTarget::SettingHudLabels),
        );

        let audio_lbl = if state.runtime.audio_muted {
            "音效: 关"
        } else {
            "音效: 开"
        };
        self.draw_toggle_pill(
            SET_AUDIO_BTN,
            audio_lbl,
            !state.runtime.audio_muted,
            GREEN_OK,
            state.hovered == Some(HitTarget::SettingAudio),
        );

        // Footer
        self.draw_secondary_btn(
            SET_DEFAULTS_BTN,
            "恢复默认",
            state.hovered == Some(HitTarget::SettingDefaults),
        );
        self.text_left(
            (148.0, 463.0),
            12.8,
            false,
            "武器池、帧率与开关即时生效 · 弹数/箱子数下回合生效",
            TEXT_SECONDARY,
        );
        self.draw_primary_cta(
            SET_APPLY_BTN,
            "应用并返回",
            state.hovered == Some(HitTarget::SettingApplyClose),
        );
    }

    // ------------------------------------------------------------------------
    // Tab 4: 回放工坊
    // ------------------------------------------------------------------------
    fn draw_tab_replay(&mut self, state: &MenuOverlayState) {
        self.text_left((20.0, 78.0), 18.0, true, "回放工坊 · 精选 .ttrep 录像", TEXT_PRIMARY);
        self.text_left(
            (20.0, 100.0),
            12.8,
            false,
            "点击录像立即播放 · Space 暂停 · [ ] 倍速 · G 残局接管 · 点击进度条跳转",
            TEXT_SECONDARY,
        );

        self.draw_small_btn(
            REPLAY_REFRESH_BTN,
            "刷新列表",
            true,
            state.hovered == Some(HitTarget::ReplayRefresh),
        );
        if state.runtime.in_replay {
            let hover = state.hovered == Some(HitTarget::ReplayExit);
            self.rounded_box(
                REPLAY_EXIT_BTN,
                6.0,
                if hover { RED_HOVER } else { RED_TINT },
                255,
                RED_4399,
                1.2,
            );
            self.text_centered(
                REPLAY_EXIT_BTN.center(),
                13.0,
                true,
                "退出回放",
                if hover { CARD_WHITE } else { RED_4399 },
            );
        }

        if state.replays.is_empty() {
            let empty = Area::new(20.0, 124.0, 720.0, 180.0);
            self.rounded_box(empty, 9.0, SURFACE_GRAY, 255, BORDER_LIGHT, 1.2);
            self.text_centered(
                (empty.center().0, empty.center().1 - 14.0),
                16.0,
                true,
                "未在 sample_replays/ 目录找到 .ttrep 回放文件",
                TEXT_PRIMARY,
            );
            self.text_centered(
                (empty.center().0, empty.center().1 + 16.0),
                13.5,
                false,
                "可将录像文件放入 sample_replays/ 后点击右上角「刷新列表」",
                TEXT_SECONDARY,
            );
        } else {
            for (idx, entry) in state.replays.iter().take(5).enumerate() {
                let area = replay_card(idx);
                let is_playing = state
                    .runtime
                    .active_replay_name
                    .as_deref()
                    .is_some_and(|n| n == entry.filename);
                let hovered = state.hovered == Some(HitTarget::ReplayPlay(idx));
                let (bg, border, sw) = if is_playing {
                    (BLUE_TINT, BLUE_4399, 1.8)
                } else if hovered {
                    (RED_TINT, RED_4399, 1.5)
                } else {
                    (SURFACE_GRAY, BORDER_LIGHT, 1.1)
                };
                self.rounded_box(area, 8.0, bg, 255, border, sw);

                // Left REC badge
                let rec = Area::new(area.x + 12.0, area.y + 14.0, 44.0, 24.0);
                self.rounded_box(
                    rec,
                    5.0,
                    if is_playing { BLUE_4399 } else { RED_4399 },
                    255,
                    if is_playing { BLUE_4399 } else { RED_4399 },
                    0.8,
                );
                self.text_centered(rec.center(), 12.0, true, "REC", CARD_WHITE);

                self.text_left(
                    (area.x + 68.0, area.y + 19.0),
                    15.0,
                    true,
                    &entry.display_title,
                    TEXT_PRIMARY,
                );
                self.text_left(
                    (area.x + 68.0, area.y + 39.0),
                    12.5,
                    false,
                    &format!("{}  ·  {}", entry.filename, entry.size_label()),
                    TEXT_SECONDARY,
                );

                let play_pill = Area::new(area.x + area.w - 94.0, area.y + 11.0, 82.0, 30.0);
                self.rounded_box(
                    play_pill,
                    6.0,
                    if is_playing {
                        BLUE_4399
                    } else if hovered {
                        RED_HOVER
                    } else {
                        RED_4399
                    },
                    255,
                    if is_playing { BLUE_DARK } else { RED_DARK },
                    1.0,
                );
                self.text_centered(
                    play_pill.center(),
                    13.5,
                    true,
                    if is_playing { "播放中" } else { "播放" },
                    CARD_WHITE,
                );
            }
        }

        // Bottom footer
        if state.runtime.in_replay {
            self.draw_primary_cta(
                DUEL_START_BTN,
                "退出回放返回实战",
                state.hovered == Some(HitTarget::ReplayExit),
            );
            self.draw_secondary_btn(
                RESUME_BTN,
                "收起菜单观看",
                state.hovered == Some(HitTarget::ResumeMatch),
            );
            if let Some(ref active) = state.runtime.active_replay_name {
                self.text_left(
                    (380.0, 460.0),
                    13.5,
                    true,
                    &format!("当前正在播放：{active}"),
                    BLUE_4399,
                );
            }
        } else {
            self.draw_secondary_btn(
                DUEL_START_BTN,
                "返回当前对局",
                state.hovered == Some(HitTarget::ResumeMatch),
            );
            self.text_left(
                (232.0, 460.0),
                13.5,
                false,
                &format!("共扫描到 {} 个 .ttrep 精选录像文件", state.replays.len()),
                TEXT_SECONDARY,
            );
        }
    }

    // ========================================================================
    // UI Primitives
    // ========================================================================

    fn draw_primary_cta(&mut self, area: Area, label: &str, hovered: bool) {
        self.rounded_shadow(area, 8.0, 0.0, 2.0, 32);
        self.rounded_box(
            area,
            8.0,
            if hovered { RED_HOVER } else { RED_4399 },
            255,
            RED_DARK,
            1.2,
        );
        self.text_centered(area.center(), 16.0, true, label, CARD_WHITE);
    }

    fn draw_secondary_btn(&mut self, area: Area, label: &str, hovered: bool) {
        self.rounded_box(
            area,
            8.0,
            if hovered { SURFACE_HOVER } else { CARD_WHITE },
            255,
            if hovered { BORDER_HOVER } else { BORDER_MED },
            1.2,
        );
        self.text_centered(area.center(), 14.5, true, label, TEXT_PRIMARY);
    }

    fn draw_small_btn(&mut self, area: Area, label: &str, enabled: bool, hovered: bool) {
        let (bg, border, fg) = if !enabled {
            (SURFACE_MUTED, BORDER_LIGHT, TEXT_SUBTLE)
        } else if hovered {
            (SURFACE_HOVER, BORDER_HOVER, TEXT_PRIMARY)
        } else {
            (CARD_WHITE, BORDER_MED, TEXT_PRIMARY)
        };
        self.rounded_box(area, 6.0, bg, 255, border, 1.0);
        self.text_centered(area.center(), 13.0, true, label, fg);
    }

    fn draw_toggle_pill(
        &mut self,
        area: Area,
        label: &str,
        active: bool,
        active_bg: u32,
        hovered: bool,
    ) {
        let (bg, border, fg) = if active {
            (active_bg, active_bg, CARD_WHITE)
        } else if hovered {
            (SURFACE_HOVER, BORDER_HOVER, TEXT_PRIMARY)
        } else {
            (CARD_WHITE, BORDER_MED, TEXT_PRIMARY)
        };
        self.rounded_box(area, 6.0, bg, 255, border, 1.1);
        self.text_centered(area.center(), 13.2, true, label, fg);
    }

    fn draw_checkbox_pill(&mut self, area: Area, label: &str, checked: bool, hovered: bool) {
        let (bg, border) = if checked {
            (RED_TINT, RED_SOFT_BORDER)
        } else if hovered {
            (SURFACE_HOVER, BORDER_HOVER)
        } else {
            (CARD_WHITE, BORDER_MED)
        };
        self.rounded_box(area, 6.0, bg, 255, border, 1.1);
        let box_area = Area::new(area.x + 8.0, area.center().1 - 7.5, 15.0, 15.0);
        self.draw_checkbox(box_area, checked);
        self.text_left((area.x + 28.0, area.center().1), 13.2, true, label, TEXT_PRIMARY);
    }

    fn draw_inline_badge(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        bg: u32,
        fg: u32,
    ) {
        let area = Area::new(x, y, w, h);
        self.rounded_box(area, 4.0, bg, 255, bg, 0.5);
        self.text_centered(area.center(), 11.2, true, label, fg);
    }

    fn draw_stepper_row(
        &mut self,
        y: f32,
        label: &str,
        value: u8,
        hover_minus: bool,
        hover_plus: bool,
    ) {
        self.text_left((338.0, y + 14.0), 14.0, true, label, TEXT_PRIMARY);
        let minus = setting_stepper_btn(y, -1);
        let plus = setting_stepper_btn(y, 1);
        self.draw_small_btn(minus, "−", true, hover_minus);
        self.text_centered((671.0, y + 14.0), 16.5, true, &value.to_string(), TEXT_PRIMARY);
        self.draw_small_btn(plus, "+", true, hover_plus);
    }

    fn draw_switch_row(&mut self, area: Area, label: &str, enabled: bool, hovered: bool) {
        self.rounded_box(
            area,
            7.0,
            if hovered { SURFACE_HOVER } else { CARD_WHITE },
            255,
            if enabled { RED_SOFT_BORDER } else { BORDER_MED },
            1.0,
        );
        self.text_left((area.x + 12.0, area.center().1), 13.5, true, label, TEXT_PRIMARY);
        let sw = Area::new(area.x + area.w - 46.0, area.center().1 - 9.0, 36.0, 18.0);
        self.rounded_box(
            sw,
            9.0,
            if enabled { RED_4399 } else { BORDER_MED },
            255,
            if enabled { RED_DARK } else { BORDER_MED },
            0.8,
        );
        let knob_x = sw.x + if enabled { 27.0 } else { 9.0 };
        self.circle((knob_x, sw.center().1), 6.5, CARD_WHITE);
    }

    fn draw_checkbox(&mut self, area: Area, enabled: bool) {
        if enabled {
            self.rounded_box(area, 4.0, RED_4399, 255, RED_DARK, 0.8);
            let mut check = PathBuilder::new();
            trace_line(&mut check, &[(-4.0, 0.2), (-1.0, 3.2), (4.5, -3.2)]);
            self.stroke_symbol(check, area.center(), CARD_WHITE, 1.9);
        } else {
            self.rounded_box(area, 4.0, CARD_WHITE, 255, BORDER_HOVER, 1.2);
        }
    }

    fn draw_weapon_icon(&mut self, center: (f32, f32), weapon: WeaponKind, color: u32) {
        let mut icon = PathBuilder::new();
        match weapon {
            WeaponKind::Laser => {
                icon.push_rect(Rect::from_ltrb(-8.0, -3.0, -3.0, 3.0).unwrap());
                trace_line(&mut icon, &[(-3.0, 0.0), (8.0, 0.0)]);
                trace_line(&mut icon, &[(5.0, -4.0), (8.0, -6.0)]);
                trace_line(&mut icon, &[(5.0, 4.0), (8.0, 6.0)]);
            }
            WeaponKind::Frag => {
                icon.push_circle(-1.0, 2.0, 5.0);
                trace_line(&mut icon, &[(1.0, -3.0), (3.0, -6.0), (5.0, -6.0)]);
                trace_line(&mut icon, &[(6.0, -3.0), (8.0, -2.0)]);
            }
            WeaponKind::Gatling => {
                trace_line(&mut icon, &[(-7.0, -6.0), (-7.0, 6.0)]);
                for y in [-4.0, 0.0, 4.0] {
                    trace_line(&mut icon, &[(-7.0, y), (8.0, y)]);
                }
            }
            WeaponKind::Homing => {
                icon.push_circle(0.0, 0.0, 5.5);
                for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    trace_line(&mut icon, &[(3.5 * x, 3.5 * y), (8.0 * x, 8.0 * y)]);
                }
            }
            WeaponKind::DeathRay => {
                trace_line(
                    &mut icon,
                    &[
                        (2.0, -8.0),
                        (-5.0, 1.0),
                        (1.0, 1.0),
                        (-2.0, 8.0),
                        (6.0, -2.0),
                        (0.0, -2.0),
                        (2.0, -8.0),
                    ],
                );
            }
            WeaponKind::Mine => {
                trace_line(
                    &mut icon,
                    &[
                        (-8.0, 5.0),
                        (-5.0, -1.0),
                        (5.0, -1.0),
                        (8.0, 5.0),
                        (-8.0, 5.0),
                    ],
                );
                trace_line(&mut icon, &[(0.0, -4.0), (0.0, -7.0)]);
            }
            WeaponKind::RcMissile => {
                icon.push_rect(Rect::from_ltrb(-5.0, -1.0, 5.0, 7.0).unwrap());
                trace_line(&mut icon, &[(0.0, -1.0), (0.0, -4.0)]);
                trace_line(&mut icon, &[(-6.0, -5.0), (0.0, -8.0), (6.0, -5.0)]);
            }
            WeaponKind::Bullet => return,
        }
        self.stroke_symbol(icon, center, color, 1.6);
    }

    fn stroke_symbol(&mut self, symbol: PathBuilder, center: (f32, f32), color: u32, width: f32) {
        if let Some(path) = symbol.finish() {
            self.pixmap.stroke_path(
                &path,
                &paint(color, 255),
                &Stroke {
                    width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                },
                self.transform.pre_translate(center.0, center.1),
                None,
            );
        }
    }

    fn circle(&mut self, center: (f32, f32), radius: f32, rgb: u32) {
        if let Some(path) = PathBuilder::from_circle(center.0, center.1, radius) {
            self.pixmap.fill_path(
                &path,
                &paint(rgb, 255),
                FillRule::Winding,
                self.transform,
                None,
            );
        }
    }

    fn rounded_shadow(&mut self, area: Area, radius: f32, dx: f32, dy: f32, opacity: u8) {
        let shadow = Area::new(area.x + dx, area.y + dy, area.w, area.h).inset(-1.0, -1.0);
        if let Some(path) = rounded_rect_path(shadow, radius + 1.0) {
            self.pixmap.fill_path(
                &path,
                &paint(0x000000, opacity),
                FillRule::Winding,
                self.transform,
                None,
            );
        }
    }

    fn rounded_box(
        &mut self,
        area: Area,
        radius: f32,
        bg: u32,
        opacity: u8,
        border: u32,
        stroke_width: f32,
    ) {
        if let Some(path) = rounded_rect_path(area, radius) {
            self.pixmap.fill_path(
                &path,
                &paint(bg, opacity),
                FillRule::Winding,
                self.transform,
                None,
            );
            if stroke_width > 0.0 {
                self.pixmap.stroke_path(
                    &path,
                    &paint(border, 255),
                    &Stroke {
                        width: stroke_width,
                        ..Stroke::default()
                    },
                    self.transform,
                    None,
                );
            }
        }
    }

    fn rounded_top_bar(&mut self, area: Area, radius: f32, bg: u32) {
        let Area { x, y, w, h } = area.inset(0.8, 0.8);
        let r = radius.min(w * 0.5).min(h);
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.quad_to(x + w, y, x + w, y + r);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.line_to(x, y + r);
        pb.quad_to(x, y, x + r, y);
        pb.close();
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(
                &path,
                &paint(bg, 255),
                FillRule::Winding,
                self.transform,
                None,
            );
        }
    }

    fn fill(&mut self, area: Area, color: u32, opacity: u8) {
        if let Some(rect) = Rect::from_xywh(area.x, area.y, area.w, area.h) {
            self.pixmap
                .fill_rect(rect, &paint(color, opacity), self.transform, None);
        }
    }

    fn text_transform(&self, path: &SkiaPath, point: (f32, f32), center_x: bool) -> Transform {
        let bounds = path.bounds();
        let x = if center_x {
            (bounds.left() + bounds.right()) * 0.5
        } else {
            bounds.left()
        };
        let y = (bounds.top() + bounds.bottom()) * 0.5;
        self.transform.pre_translate(point.0 - x, point.1 - y)
    }

    fn text_centered(&mut self, center: (f32, f32), size: f32, bold: bool, text: &str, rgb: u32) {
        let width = self.font.measure(text, size, bold);
        let x = center.0 - width * 0.5;
        let baseline_y = center.1 + size * 0.35;
        self.font
            .draw_run(self.pixmap, self.transform, (x, baseline_y), size, bold, text, rgb, 255);
    }

    fn text_left(&mut self, anchor: (f32, f32), size: f32, bold: bool, text: &str, rgb: u32) {
        let baseline_y = anchor.1 + size * 0.35;
        self.font.draw_run(
            self.pixmap,
            self.transform,
            (anchor.0, baseline_y),
            size,
            bold,
            text,
            rgb,
            255,
        );
    }

    fn text_right(&mut self, anchor: (f32, f32), size: f32, bold: bool, text: &str, rgb: u32) {
        let width = self.font.measure(text, size, bold);
        let baseline_y = anchor.1 + size * 0.35;
        self.font.draw_run(
            self.pixmap,
            self.transform,
            (anchor.0 - width, baseline_y),
            size,
            bold,
            text,
            rgb,
            255,
        );
    }
}

fn rounded_rect_path(area: Area, radius: f32) -> Option<SkiaPath> {
    let Area { x, y, w, h } = area;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.min(w * 0.5).min(h * 0.5);
    let mut path = PathBuilder::new();
    path.move_to(x + r, y);
    path.line_to(x + w - r, y);
    path.quad_to(x + w, y, x + w, y + r);
    path.line_to(x + w, y + h - r);
    path.quad_to(x + w, y + h, x + w - r, y + h);
    path.line_to(x + r, y + h);
    path.quad_to(x, y + h, x, y + h - r);
    path.line_to(x, y + r);
    path.quad_to(x, y, x + r, y);
    path.close();
    path.finish()
}

fn trace_line(path: &mut PathBuilder, points: &[(f32, f32)]) {
    if let Some((&(x, y), rest)) = points.split_first() {
        path.move_to(x, y);
        for &(x, y) in rest {
            path.line_to(x, y);
        }
    }
}

fn paint(color: u32, opacity: u8) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(Color::from_rgba8(
        (color >> 16) as u8,
        (color >> 8) as u8,
        color as u8,
        opacity,
    ));
    paint
}

/// 查找 `bots/<name>.py` 路径，兼容从仓库根目录、crate 目录或 `target/release/` 运行。
#[allow(dead_code)]
pub fn resolve_bot_script(rel_path: &str) -> Option<PathBuf> {
    let rel = Path::new(rel_path);
    let mut candidates = vec![
        rel.to_path_buf(),
        PathBuf::from("tank-trouble-rust").join(rel),
        PathBuf::from("..").join(rel),
        PathBuf::from("../..").join(rel),
    ];
    if let Ok(exe) = env::current_exe() {
        for depth in 1..=4 {
            if let Some(anc) = exe.ancestors().nth(depth) {
                candidates.push(anc.join(rel));
            }
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_menu_font_caches_arbitrary_chinese_and_ascii_chars() {
        let Some(mut font) = MenuFont::load() else {
            return;
        };
        let w1 = font.measure("原版 1v1 · Master4399 · 诡雷控场师 · 01_master_vs_laika.ttrep", 14.0, true);
        let w2 = font.measure("护盾道具乱斗 · 死光炮 · 回放工坊", 12.0, false);
        assert!(w1 > 100.0);
        assert!(w2 > 50.0);
        assert!(font.glyphs.len() >= 25);
    }

    #[test]
    fn right_rail_and_modal_hit_test_switch_tabs_roster_and_emit_events() {
        let mut menu = MenuOverlayState::default();
        let win = (1280, 720);
        assert!(!menu.pauses_battle());

        // Click Rail "1v1选敌" -> opens Modal on Tab 1 (Duel)
        let rail = RailLayout::for_window(win, false);
        let buttons = rail.buttons();
        let (_, duel_btn) = buttons.iter().find(|(t, _)| *t == HitTarget::RailQuickDuel).unwrap();
        let ev = menu.click_window(duel_btn.center().0, duel_btn.center().1, win);
        assert_eq!(ev, MenuEvent::Consumed);
        assert!(menu.pauses_battle());
        assert_eq!(menu.active_tab(), MenuTab::Duel);

        // Inside Modal Tab 1: pick Master4399 (index 1), enable Brawl, click Start
        let modal = ModalLayout::for_window(win);
        let to_win = |a: Area| {
            let (cx, cy) = a.center();
            (modal.origin_x + cx * modal.scale, modal.origin_y + cy * modal.scale)
        };
        let (x, y) = to_win(duel_bot_card(1));
        assert_eq!(menu.click_window(x, y, win), MenuEvent::Consumed);
        let (x, y) = to_win(DUEL_RULE_BRAWL);
        assert_eq!(menu.click_window(x, y, win), MenuEvent::Consumed);
        let (x, y) = to_win(DUEL_START_BTN);
        match menu.click_window(x, y, win) {
            MenuEvent::StartMatch(cfg) => {
                assert!(cfg.brawl);
                assert_eq!(cfg.slots, vec![SlotController::Human(0), SlotController::Bot(BotKind::Master4399)]);
            }
            other => panic!("expected StartMatch, got {other:?}"),
        }
        assert!(!menu.pauses_battle());

        // Switch to Tab 2 (Multi), cycle slot 1 bot, test weapon sandbox button
        menu.open_tab(MenuTab::Multi);
        let initial_bot = menu.multi_bot_slots[0];
        let total_now = menu.multi_total_players();
        let (x, y) = to_win(multi_slot_card(1, total_now));
        assert_eq!(menu.click_window(x, y, win), MenuEvent::Consumed);
        assert_eq!(menu.multi_bot_slots[0], initial_bot.next());

        let (x, y) = to_win(SANDBOX_PILLS[0].1);
        assert_eq!(menu.click_window(x, y, win), MenuEvent::GrantWeapon(WeaponKind::DeathRay));

        // Switch to CustomTeams mode, click 8v8 preset, cycle P1's team pill, and start match!
        let (x, y) = to_win(MULTI_MODE_CUSTOM);
        assert_eq!(menu.click_window(x, y, win), MenuEvent::Consumed);
        assert_eq!(menu.multi_mode, MultiMode::CustomTeams);

        let (_, area_8v8) = MULTI_PRESETS
            .iter()
            .find(|(t, _)| *t == HitTarget::MultiPreset8v8Epic)
            .unwrap();
        let (x, y) = to_win(*area_8v8);
        assert_eq!(menu.click_window(x, y, win), MenuEvent::Consumed);
        assert_eq!(menu.multi_total_players(), 16);
        assert_eq!(menu.multi_slot_teams[0], 0);
        assert_eq!(menu.multi_slot_teams[8], 1);

        // Clicking P1's team pill cycles 0 -> 1 -> 2 -> 3 -> 0
        let (px, py) = to_win(multi_slot_team_pill(0, 16));
        assert_eq!(menu.click_window(px, py, win), MenuEvent::Consumed);
        assert_eq!(menu.multi_slot_teams[0], 1);
        assert_eq!(menu.click_window(px, py, win), MenuEvent::Consumed);
        assert_eq!(menu.multi_slot_teams[0], 2);
        assert_eq!(menu.click_window(px, py, win), MenuEvent::Consumed);
        assert_eq!(menu.multi_slot_teams[0], 3);
        assert_eq!(menu.click_window(px, py, win), MenuEvent::Consumed);
        assert_eq!(menu.multi_slot_teams[0], 0);

        // Auto-balance guard if all slots are on the same team
        menu.multi_slot_teams = [2; 16];
        let balanced = menu.build_multi_config();
        let teams = balanced.custom_teams.expect("custom_teams must be set");
        assert_eq!(teams.len(), 16);
        assert!(teams.iter().any(|&t| t != teams[0]));

        // Clicking Rail Brawl when modal is closed emits ToggleBrawl
        menu.close();
        let (_, brawl_btn) = buttons.iter().find(|(t, _)| *t == HitTarget::RailBrawl).unwrap();
        assert_eq!(
            menu.click_window(brawl_btn.center().0, brawl_btn.center().1, win),
            MenuEvent::ToggleBrawl
        );
    }

    #[test]
    fn multi_tab_allows_switching_and_removing_p1_for_all_ai_matches() {
        let mut menu = MenuOverlayState::default();
        let win = (1280, 720);
        menu.open_tab(MenuTab::Multi);
        let modal = ModalLayout::for_window(win);
        let to_win = |a: Area| {
            let (cx, cy) = a.center();
            (modal.origin_x + cx * modal.scale, modal.origin_y + cy * modal.scale)
        };

        // Switch to CustomTeams with 4 players: [P1(Red), Master(Red), Sniper(Blue), Rusher(Blue)]
        let (x, y) = to_win(MULTI_MODE_CUSTOM);
        assert_eq!(menu.click_window(x, y, win), MenuEvent::Consumed);
        menu.multi_slot_teams[0] = 0;
        menu.multi_slot_teams[1] = 0;
        menu.multi_slot_teams[2] = 1;
        menu.multi_slot_teams[3] = 1;

        // 1. Clicking P1 card body cycles Human(0) -> Bot(Laika) -> ... -> Human(0)
        let card0 = multi_slot_card(0, 4);
        let (x, y) = to_win(Area::new(card0.x + 20.0, card0.y + 18.0, 20.0, 10.0));
        assert_eq!(menu.click_window(x, y, win), MenuEvent::Consumed);
        assert_eq!(menu.multi_p1, SlotController::Bot(BotKind::Laika));
        assert!(menu.build_multi_config().slots.iter().all(|s| !s.is_human()));

        // Cycle through remaining bots back to Human(0)
        for _ in 0..5 {
            assert_eq!(menu.click_window(x, y, win), MenuEvent::Consumed);
        }
        assert_eq!(menu.multi_p1, SlotController::Human(0));

        // 2. Clicking "删1P" removes P1, shifts slot 1 (Master, Red) into slot 0, and shrinks total 4 -> 3!
        let (rx, ry) = to_win(multi_p1_remove_pill(4));
        assert_eq!(menu.click_window(rx, ry, win), MenuEvent::Consumed);
        assert_eq!(menu.multi_total_players(), 3);
        assert_eq!(menu.multi_p1, SlotController::Bot(BotKind::Master4399));
        let cfg = menu.build_multi_config();
        assert_eq!(cfg.slots.len(), 3);
        assert!(cfg.slots.iter().all(|s| !s.is_human()));
        assert_eq!(cfg.custom_teams, Some(vec![0, 1, 1]));
    }
}
