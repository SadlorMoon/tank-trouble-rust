//! 对战菜单、偏好设置及基于逻辑 tick 的覆盖层。坐标使用 692 × 480 逻辑舞台。

use std::collections::HashMap;
use std::num::NonZeroUsize;

use tank_core::config::{MOVIEHEIGHT, MOVIEWIDTH};
use tank_core::crate_pickup::{CRATESPAWNMAZESIZESCALE, CRATESPAWNTIMEBASE, CRATESPAWNTIMERANDOM};
use tank_core::{
    Battle, BattleError, BattleSettings, CrateSettings, EquipmentKind, GameRng, MazeOptions, Point,
    RenderSnapshot, SplitMix64, TankId, WeaponKind,
};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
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
            Self::Brawl => "快速乱斗",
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

    /// 传递所选值。当前内核另外对可同时在场的普通弹执行 5 发硬上限。
    pub fn battle_settings(&self) -> BattleSettings {
        BattleSettings {
            max_bullets: usize::from(self.max_bullets),
            use_smooth_collision: self.use_smooth_collision,
        }
    }

    pub fn new_random_battle(
        &self,
        mode: GameMode,
        fixed_maze: Option<MazeOptions>,
        seed: u64,
    ) -> Result<Battle, BattleError> {
        let crates = CrateSettings::new(
            usize::from(self.max_crates),
            self.crate_spawn_speed.delay_multiplier(),
        );
        let mut battle = Battle::new_random_round_with_options(
            mode.participants().len(),
            self.battle_settings().with_crates(crates),
            fixed_maze,
            seed,
        )?;
        self.configure_new_round(&mut battle, seed);
        Ok(battle)
    }

    /// 仅同步当前局的箱子武器池，不覆盖在场坦克已持有的武器。
    pub fn apply_weapon_pool(&self, battle: &mut Battle) {
        let weapons: Vec<_> = self.enabled_weapons().collect();
        battle.set_enabled_specials(if self.max_crates == 0 { &[] } else { &weapons });
    }

    /// 在新一局出生后调用一次。开局抽签使用独立于内核的随机流。
    /// 箱数为 0 时关闭箱子奖池；正数上限与刷新速率由 `new_random_battle` 传入 `CrateSettings`。
    pub fn configure_new_round(&self, battle: &mut Battle, seed: u64) {
        self.apply_weapon_pool(battle);
        let weapons: Vec<_> = self.enabled_weapons().collect();
        if !self.random_opening || weapons.is_empty() {
            return;
        }

        let mut rng =
            SplitMix64::new(seed ^ battle.round_number().wrapping_mul(0xD133_71C9_5A2B_61E3));
        // 快速乱斗另有蛮牛可抽，剩余开局装备独立以 1/5 概率附加护盾。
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
    rgb: 0x00FF00,
    is_ai: false,
};
const P3: Participant = Participant {
    name: "玩家 3",
    rgb: 0x0000FF,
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

impl GameMode {
    pub const CHOICES: [Self; 4] = [
        Self::VersusLaika,
        Self::LocalTwo,
        Self::LocalThree,
        Self::LaikaDuel,
    ];

    /// 下标对应 `TankId`。宿主据此分配本地输入和 AI。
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
    /// 模式菜单打开时的数字快捷键 1–4。
    ModeNumber(u8),
    Enter,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEvent {
    Ignored,
    Consumed,
    StartMatch(GameMode),
    ApplySettings(GamePreferences),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundSummary {
    Winner(TankId),
    Draw,
}

#[derive(Clone, Copy, Debug)]
pub struct NameTag {
    pub participant: Participant,
    pub center: Point,
    pub opacity: u8,
}

#[derive(Debug)]
pub struct MenuOverlayState {
    mode: GameMode,
    show_modes: bool,
    preferences: GamePreferences,
    draft: Option<GamePreferences>,
    round_start: Option<(u64, u64)>,
}

impl Default for MenuOverlayState {
    fn default() -> Self {
        Self {
            mode: GameMode::default(),
            show_modes: true,
            preferences: GamePreferences::default(),
            draft: None,
            round_start: None,
        }
    }
}

impl MenuOverlayState {
    pub const fn preferences(&self) -> &GamePreferences {
        &self.preferences
    }

    pub const fn pauses_battle(&self) -> bool {
        self.show_modes || self.draft.is_some()
    }

    /// 宿主成功创建新比赛后调用。新比赛的回合编号可以与上一场相同。
    pub fn start_match(&mut self, mode: GameMode, snapshot: &RenderSnapshot) {
        self.mode = mode;
        self.show_modes = false;
        self.draft = None;
        self.round_start = None;
        self.observe_snapshot(snapshot);
    }

    /// 传入每个逻辑 tick 的快照，包括新回合刚生成时的第一帧。
    pub fn observe_snapshot(&mut self, snapshot: &RenderSnapshot) {
        let round = snapshot.round_number();
        if self.round_start.is_none_or(|(current, _)| round > current) {
            self.round_start = Some((round, snapshot.tick()));
        }
    }

    pub fn key(&mut self, key: MenuKey) -> MenuEvent {
        if self.draft.is_some() {
            return match key {
                MenuKey::ToggleSettings | MenuKey::Enter => self.apply_settings(),
                MenuKey::Escape => {
                    self.draft = None;
                    MenuEvent::Consumed
                }
                _ => MenuEvent::Consumed,
            };
        }
        match key {
            MenuKey::ToggleModes => {
                self.show_modes = self.round_start.is_none() || !self.show_modes;
                MenuEvent::Consumed
            }
            MenuKey::ToggleSettings => self.toggle_settings(),
            MenuKey::ModeNumber(number) if self.show_modes => number
                .checked_sub(1)
                .and_then(|index| GameMode::CHOICES.get(usize::from(index)))
                .map_or(MenuEvent::Consumed, |&mode| MenuEvent::StartMatch(mode)),
            MenuKey::Enter if self.show_modes => MenuEvent::StartMatch(self.mode),
            MenuKey::Escape if self.show_modes && self.round_start.is_some() => {
                self.show_modes = false;
                MenuEvent::Consumed
            }
            _ if self.show_modes => MenuEvent::Consumed,
            _ => MenuEvent::Ignored,
        }
    }

    /// 点击测试使用逻辑舞台坐标，调用方负责将窗口坐标反变换。
    pub fn click(&mut self, x: f32, y: f32) -> MenuEvent {
        if self.gear().contains(x, y)
            || (self.show_modes && self.draft.is_none() && MODE_SETTINGS.contains(x, y))
        {
            return self.toggle_settings();
        }
        if let Some(draft) = &mut self.draft {
            if APPLY.contains(x, y) {
                return self.apply_settings();
            }
            if CANCEL.contains(x, y) {
                return self.key(MenuKey::Escape);
            }
            if let Some(control) = settings_controls().find(|control| control.area().contains(x, y))
            {
                control.edit(draft);
            }
            return MenuEvent::Consumed;
        }
        if self.show_modes {
            if MODE_START.contains(x, y) {
                return self.key(MenuKey::Enter);
            }
            if MODE_BACK.contains(x, y) {
                return self.key(MenuKey::Escape);
            }
            return GameMode::CHOICES
                .into_iter()
                .enumerate()
                .find(|(index, _)| mode_card(*index).contains(x, y))
                .map_or(MenuEvent::Consumed, |(_, mode)| MenuEvent::StartMatch(mode));
        }
        MenuEvent::Ignored
    }

    pub fn name_tags<'a>(
        &'a self,
        snapshot: &'a RenderSnapshot,
        origin: Point,
        position: impl Fn(TankId) -> Option<Point> + 'a,
    ) -> impl Iterator<Item = NameTag> + 'a {
        let opacity = self.tag_opacity(snapshot);
        let participants = self.mode.participants();
        snapshot.tanks().iter().filter_map(move |tank| {
            if opacity == 0 || !tank.alive {
                return None;
            }
            let participant = *participants.get(tank.id)?;
            let center = position(tank.id).unwrap_or(tank.pose.position);
            // AS2 的 18 px 文本框在锚点上方 20 px，按字形居中绘制。
            let y = (center.y - 0.55 * snapshot.scale()).max(10.0) - 9.0;
            Some(NameTag {
                participant,
                center: Point::new(origin.x + center.x, origin.y + y),
                opacity,
            })
        })
    }

    pub fn round_summary(&self, snapshot: &RenderSnapshot) -> Option<RoundSummary> {
        if self.round_start?.0 != snapshot.round_number() || !snapshot.phase().frozen() {
            return None;
        }
        let mut survivors = snapshot.tanks().iter().filter(|tank| tank.alive);
        match (survivors.next(), survivors.next()) {
            (Some(tank), None) => Some(RoundSummary::Winner(tank.id)),
            (None, _) => Some(RoundSummary::Draw),
            _ => None,
        }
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

    fn gear(&self) -> Area {
        Area::new(
            636.0,
            if self.show_modes { 18.0 } else { 426.0 },
            38.0,
            38.0,
        )
    }

    fn toggle_settings(&mut self) -> MenuEvent {
        if self.draft.is_some() {
            self.apply_settings()
        } else {
            self.draft = Some(self.preferences);
            MenuEvent::Consumed
        }
    }

    fn apply_settings(&mut self) -> MenuEvent {
        let Some(draft) = self.draft.take() else {
            return MenuEvent::Ignored;
        };
        self.preferences = draft;
        MenuEvent::ApplySettings(draft)
    }
}

#[derive(Clone, Copy)]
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
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    fn center(self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

const STAGE: Area = Area::new(0.0, 0.0, MOVIEWIDTH as f32, MOVIEHEIGHT as f32);
const MODES: Area = Area::new(70.0, 66.0, 552.0, 352.0);
const MODE_SETTINGS: Area = Area::new(528.0, 18.0, 108.0, 38.0);
const MODE_START: Area = Area::new(251.0, 364.0, 176.0, 34.0);
const MODE_BACK: Area = Area::new(439.0, 364.0, 159.0, 34.0);
const SETTINGS: Area = Area::new(70.0, 34.0, 552.0, 412.0);
const ALL: Area = Area::new(230.0, 116.0, 74.0, 26.0);
const SMOOTH: Area = Area::new(344.0, 302.0, 254.0, 34.0);
const RANDOM: Area = Area::new(344.0, 342.0, 254.0, 34.0);
const DEFAULTS: Area = Area::new(94.0, 391.0, 108.0, 35.0);
const CANCEL: Area = Area::new(214.0, 391.0, 108.0, 35.0);
const APPLY: Area = Area::new(442.0, 391.0, 156.0, 35.0);

fn mode_card(index: usize) -> Area {
    Area::new(
        94.0 + (index % 2) as f32 * 260.0,
        159.0 + (index / 2) as f32 * 98.0,
        244.0,
        84.0,
    )
}

#[derive(Clone, Copy)]
enum SettingControl {
    Weapon(usize),
    All,
    Bullets(i8),
    Crates(i8),
    CrateSpeed(usize),
    SmoothCollision,
    RandomOpening,
    Defaults,
}

fn settings_controls() -> impl Iterator<Item = SettingControl> {
    use SettingControl::*;
    (0..SPECIALS.len())
        .map(Weapon)
        .chain([All, Bullets(-1), Bullets(1), Crates(-1), Crates(1)])
        .chain((0..CrateSpawnSpeed::CHOICES.len()).map(CrateSpeed))
        .chain([SmoothCollision, RandomOpening, Defaults])
}

impl SettingControl {
    fn area(self) -> Area {
        match self {
            Self::Weapon(index) => Area::new(94.0, 150.0 + index as f32 * 32.0, 210.0, 27.0),
            Self::All => ALL,
            Self::Bullets(step) => step_button(step, 150.0),
            Self::Crates(step) => step_button(step, 188.0),
            Self::CrateSpeed(index) => match index {
                4 => Area::new(536.0, 260.0, 62.0, 29.0),
                _ => Area::new(344.0 + index as f32 * 48.0, 260.0, 44.0, 29.0),
            },
            Self::SmoothCollision => SMOOTH,
            Self::RandomOpening => RANDOM,
            Self::Defaults => DEFAULTS,
        }
    }

    fn edit(self, draft: &mut GamePreferences) {
        match self {
            Self::Weapon(index) => {
                let weapon = SPECIALS[index];
                draft.set_weapon_enabled(weapon, !draft.weapon_enabled(weapon));
            }
            Self::All => draft.set_all_weapons(!draft.weapons.iter().all(|&enabled| enabled)),
            Self::Bullets(step) => {
                draft.set_max_bullets(draft.max_bullets().saturating_add_signed(step))
            }
            Self::Crates(step) => {
                draft.set_max_crates(draft.max_crates().saturating_add_signed(step))
            }
            Self::CrateSpeed(index) => draft.crate_spawn_speed = CrateSpawnSpeed::CHOICES[index],
            Self::SmoothCollision => draft.use_smooth_collision = !draft.use_smooth_collision,
            Self::RandomOpening => draft.random_opening = !draft.random_opening,
            Self::Defaults => *draft = GamePreferences::default(),
        }
    }
}

fn step_button(step: i8, y: f32) -> Area {
    Area::new(if step < 0 { 483.0 } else { 568.0 }, y, 30.0, 30.0)
}

const SELECT_MODE: &str = "选择对战模式";
const SETTINGS_TITLE: &str = "对战设置";
const WEAPONS_TITLE: &str = "特殊武器";
const RULES_TITLE: &str = "回合规则";
const BULLETS_LABEL: &str = "普通弹上限";
const CRATES_LABEL: &str = "在场箱子上限";
const DELAY_LABEL: &str = "箱子生成间隔";
const SMOOTH_LABEL: &str = "平滑贴墙碰撞";
const RANDOM_LABEL: &str = "随机开局装备";
const PICK_LABEL: &str = "选择模式";
const START_LABEL: &str = "开始对战";
const BACK_LABEL: &str = "返回对战";
const SETTINGS_LABEL: &str = "设置";
const ALL_LABEL: &str = "全部开启";
const NONE_LABEL: &str = "全部关闭";
const DEFAULTS_LABEL: &str = "恢复默认";
const CANCEL_LABEL: &str = "取消";
const APPLY_LABEL: &str = "应用设置";
const DRAW_LABEL: &str = "平局";
const WIN_LABEL: &str = "获胜";

/// 用宿主选定的字体预载字形。返回 `None` 表示该字体缺少界面所需的字符。
pub struct MenuFont {
    glyphs: HashMap<char, Glyph>,
}

impl MenuFont {
    pub fn from_face(face: &Face<'_>) -> Option<Self> {
        let labels = [
            SELECT_MODE,
            SETTINGS_TITLE,
            WEAPONS_TITLE,
            RULES_TITLE,
            BULLETS_LABEL,
            CRATES_LABEL,
            DELAY_LABEL,
            SMOOTH_LABEL,
            RANDOM_LABEL,
            PICK_LABEL,
            START_LABEL,
            BACK_LABEL,
            SETTINGS_LABEL,
            ALL_LABEL,
            NONE_LABEL,
            DEFAULTS_LABEL,
            CANCEL_LABEL,
            APPLY_LABEL,
            DRAW_LABEL,
            WIN_LABEL,
            " 0123456789−+",
            "1-4 Enter Esc T",
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_:/>[]|().,!?+ ",
            "菜单设置席位编排对战键盘改键添加减少当前车应用并开局重开本局返回真人鼠标猎手躲弹外部预设混战渲染帧率插值原生画面皮肤原版贴图矢量飞行物轨迹开启关闭游戏音效静音随机道具乱斗碰撞探针显示隐藏规则模式竞技场平衡全友伤经典复刻反应延迟前进后退左转右转开火请按任意新键恢复默认点击切换自由增删打身份支持度风格尾理核心内公平（）#机猎躲团队红蓝绿黄与侧退分按钮v出·",
        ]
        .into_iter()
        .chain(GameMode::CHOICES.map(GameMode::label))
        .chain([P1.name, P2.name, P3.name, LAIKA.name, LAIKA_ONE.name])
        .chain(CrateSpawnSpeed::CHOICES.map(CrateSpawnSpeed::label))
        .chain(SPECIALS.map(WeaponKind::name));
        let mut glyphs = HashMap::new();
        let unit = 1.0 / f32::from(face.units_per_em());
        for ch in labels.flat_map(str::chars) {
            if let std::collections::hash_map::Entry::Vacant(entry) = glyphs.entry(ch) {
                let Some(id) = face.glyph_index(ch) else { continue; };
                let mut outline = GlyphOutline(PathBuilder::new());
                face.outline_glyph(id, &mut outline);
                let path = outline
                    .0
                    .finish()
                    .and_then(|path| path.transform(Transform::from_scale(unit, -unit)));
                let advance = f32::from(face.glyph_hor_advance(id).unwrap_or(0)) * unit;
                entry.insert(Glyph { path, advance });
            }
        }
        Some(Self { glyphs })
    }

    #[allow(dead_code)]
    pub(crate) fn text_width(&self, text: &str, size: f32) -> f32 {
        text.chars()
            .filter_map(|ch| self.glyphs.get(&ch))
            .map(|g| g.advance * size)
            .sum()
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub(crate) fn draw_text(
        &self,
        pixmap: &mut Pixmap,
        transform: Transform,
        mut x: f32,
        baseline: f32,
        size: f32,
        text: &str,
        rgb: u32,
        alpha: u8,
    ) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(
            (rgb >> 16) as u8,
            (rgb >> 8) as u8,
            rgb as u8,
            alpha,
        ));
        p.anti_alias = true;
        for ch in text.chars() {
            if let Some(glyph) = self.glyphs.get(&ch) {
                if let Some(path) = &glyph.path {
                    let t = transform.pre_concat(Transform::from_row(
                        size, 0.0, 0.0, size, x, baseline,
                    ));
                    pixmap.fill_path(path, &p, FillRule::Winding, t, None);
                }
                x += glyph.advance * size;
            }
        }
    }
}

struct Glyph {
    path: Option<Path>,
    advance: f32,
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

const BACKDROP: u32 = 0x111B20;
const PANEL: u32 = 0x19272E;
const CARD: u32 = 0x22343C;
const ACTIVE_CARD: u32 = 0x2A3D35;
const EDGE: u32 = 0x59727C;
const TEXT: u32 = 0xF2F7F4;
const MUTED: u32 = 0xB7CACB;
const ACCENT: u32 = 0xBCE9A0;
const NEUTRAL: u32 = 0xBCD0DA;
const DISABLED: u32 = 0x889EA6;

#[derive(Clone, Copy)]
enum Shortcut {
    Hint,
    Button,
    Primary,
    Disabled,
}

/// 纯 CPU 绘制。菜单使用舞台变换，浮标可用与坦克相同的插值坐标和世界变换。
pub struct MenuPainter<'a> {
    pixmap: &'a mut Pixmap,
    font: &'a MenuFont,
    transform: Transform,
}

impl<'a> MenuPainter<'a> {
    pub fn new(pixmap: &'a mut Pixmap, font: &'a MenuFont, transform: Transform) -> Self {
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
            let Some(text) = self.text_path(tag.participant.name, 18.0) else {
                continue;
            };
            let x = tag.center.x as f32;
            let y = tag.center.y as f32;
            self.draw_text_path(&text, (x, y + 3.0), true, 0, tag.opacity / 3);
            let transform = self.text_transform(&text, (x, y), true);
            self.pixmap.stroke_path(
                &text,
                &paint(BACKDROP, tag.opacity),
                &Stroke {
                    width: 1.8,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                },
                transform,
                None,
            );
            self.draw_text_path(&text, (x, y), true, tag.participant.rgb, tag.opacity);
        }
    }

    pub fn draw_mode_menu(&mut self, state: &MenuOverlayState) {
        if !state.show_modes || state.draft.is_some() {
            return;
        }
        self.fill(STAGE, BACKDROP, 255);
        self.tile(MODES, PANEL, EDGE);
        self.left((94.0, 107.0), 31.0, SELECT_MODE, TEXT);
        self.divider(137.0);
        for (index, mode) in GameMode::CHOICES.into_iter().enumerate() {
            let card = mode_card(index);
            let selected = mode == state.mode;
            if selected {
                self.tile(card, ACTIVE_CARD, ACCENT);
                self.fill(
                    Area::new(card.x, card.y + 10.0, 4.0, card.h - 20.0),
                    ACCENT,
                    255,
                );
            } else {
                self.tile(card, CARD, EDGE);
            }
            let key = Area::new(card.x + 18.0, card.y + 24.0, 36.0, 36.0);
            self.button(key, &(index + 1).to_string(), 19.0, selected);
            self.left((card.x + 68.0, card.center().1), 20.0, mode.label(), TEXT);
        }
        self.divider(352.0);
        self.shortcut(
            Area::new(84.0, 364.0, 155.0, 34.0),
            "1-4",
            34.0,
            PICK_LABEL,
            Shortcut::Hint,
        );
        self.shortcut(MODE_START, "Enter", 50.0, START_LABEL, Shortcut::Primary);
        self.shortcut(
            MODE_BACK,
            "Esc",
            34.0,
            BACK_LABEL,
            if state.round_start.is_some() {
                Shortcut::Button
            } else {
                Shortcut::Disabled
            },
        );
        self.shortcut(MODE_SETTINGS, "T", 34.0, SETTINGS_LABEL, Shortcut::Hint);
        self.draw_settings_gear(state);
    }

    pub fn draw_settings_panel(&mut self, state: &MenuOverlayState) {
        let Some(draft) = &state.draft else { return };
        self.fill(STAGE, BACKDROP, if state.show_modes { 255 } else { 174 });
        self.tile(SETTINGS, PANEL, EDGE);
        self.left((94.0, 76.0), 29.0, SETTINGS_TITLE, TEXT);
        self.divider(106.0);
        self.fill(Area::new(323.0, 127.0, 1.0, 240.0), EDGE, 255);
        self.left((94.0, 129.0), 18.0, WEAPONS_TITLE, TEXT);
        self.left((344.0, 129.0), 18.0, RULES_TITLE, TEXT);

        let all_enabled = draft.weapons.iter().all(|&enabled| enabled);
        let all_label = if all_enabled { NONE_LABEL } else { ALL_LABEL };
        self.button(ALL, all_label, 12.0, false);
        for (index, weapon) in SPECIALS.into_iter().enumerate() {
            let area = SettingControl::Weapon(index).area();
            let enabled = draft.weapon_enabled(weapon);
            let y = area.center().1;
            self.fill(area, if enabled { CARD } else { BACKDROP }, 255);
            self.draw_weapon_icon(
                (area.x + 15.0, y),
                weapon,
                if enabled { ACCENT } else { MUTED },
            );
            self.left(
                (area.x + 33.0, y),
                15.0,
                weapon.name(),
                if enabled { TEXT } else { MUTED },
            );
            self.draw_checkbox(
                Area::new(area.x + area.w - 26.0, y - 9.0, 18.0, 18.0),
                enabled,
            );
        }

        self.draw_stepper(150.0, BULLETS_LABEL, draft.max_bullets());
        self.draw_stepper(188.0, CRATES_LABEL, draft.max_crates());
        self.left((344.0, 243.0), 15.0, DELAY_LABEL, TEXT);
        for (index, speed) in CrateSpawnSpeed::CHOICES.into_iter().enumerate() {
            self.button(
                SettingControl::CrateSpeed(index).area(),
                speed.label(),
                12.0,
                speed == draft.crate_spawn_speed,
            );
        }

        self.left((SMOOTH.x, SMOOTH.center().1), 15.0, SMOOTH_LABEL, TEXT);
        self.draw_switch(SMOOTH, draft.use_smooth_collision);
        self.left((RANDOM.x, RANDOM.center().1), 15.0, RANDOM_LABEL, TEXT);
        self.draw_switch(RANDOM, draft.random_opening);
        self.divider(382.0);
        self.button(DEFAULTS, DEFAULTS_LABEL, 14.0, false);
        self.shortcut(CANCEL, "Esc", 34.0, CANCEL_LABEL, Shortcut::Button);
        self.shortcut(APPLY, "Enter", 50.0, APPLY_LABEL, Shortcut::Primary);
        self.draw_settings_gear(state);
    }

    pub fn draw_settings_gear(&mut self, state: &MenuOverlayState) {
        let area = state.gear();
        let active = state.draft.is_some();
        let (cx, cy) = area.center();
        self.tile(
            area,
            if active { ACCENT } else { CARD },
            if active { ACCENT } else { EDGE },
        );
        let mut gear = PathBuilder::new();
        for tooth in 0..8 {
            for (index, radius) in [8.0, 11.0, 11.0, 8.0].into_iter().enumerate() {
                let angle = (tooth as f32 + index as f32 / 4.0) * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = angle.sin_cos();
                let x = cx + radius * cos;
                let y = cy + radius * sin;
                if tooth == 0 && index == 0 {
                    gear.move_to(x, y);
                } else {
                    gear.line_to(x, y);
                }
            }
        }
        gear.close();
        gear.push_circle(cx, cy, 3.6);
        if let Some(path) = gear.finish() {
            self.pixmap.fill_path(
                &path,
                &paint(if active { BACKDROP } else { TEXT }, 255),
                FillRule::EvenOdd,
                self.transform,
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
                let Some(player) = state.mode.participants().get(id) else {
                    return;
                };
                trace_line(&mut mark, &[(-5.0, 0.0), (-1.5, 4.0), (6.0, -5.0)]);
                (format!("{} {WIN_LABEL}", player.name), ACCENT)
            }
            Some(RoundSummary::Draw) => {
                trace_line(&mut mark, &[(-5.0, -2.5), (5.0, -2.5)]);
                trace_line(&mut mark, &[(-5.0, 2.5), (5.0, 2.5)]);
                (DRAW_LABEL.to_owned(), NEUTRAL)
            }
            None => return,
        };
        let banner = Area::new(239.0, 64.0, 214.0, 46.0);
        let badge = Area::new(banner.x + 10.0, banner.y + 9.0, 28.0, 28.0);
        self.tile(banner, PANEL, highlight);
        self.fill(
            Area::new(banner.x, banner.y + 4.0, 4.0, banner.h - 8.0),
            highlight,
            255,
        );
        self.tile(badge, highlight, highlight);
        self.stroke_symbol(mark, badge.center(), BACKDROP);
        self.centered(
            (banner.center().0 + 19.0, banner.center().1),
            20.0,
            &label,
            TEXT,
        );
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
        self.stroke_symbol(icon, center, color);
    }

    fn draw_checkbox(&mut self, area: Area, enabled: bool) {
        if enabled {
            self.tile(area, ACCENT, ACCENT);
            let mut check = PathBuilder::new();
            trace_line(&mut check, &[(-4.5, 0.0), (-1.0, 3.5), (5.0, -3.5)]);
            self.stroke_symbol(check, area.center(), BACKDROP);
        } else {
            self.tile(area, BACKDROP, DISABLED);
        }
    }

    fn stroke_symbol(&mut self, symbol: PathBuilder, center: (f32, f32), color: u32) {
        if let Some(path) = symbol.finish() {
            self.pixmap.stroke_path(
                &path,
                &paint(color, 255),
                &Stroke {
                    width: 1.7,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                },
                self.transform.pre_translate(center.0, center.1),
                None,
            );
        }
    }

    fn shortcut(&mut self, area: Area, key: &str, key_width: f32, label: &str, style: Shortcut) {
        let (label_color, key_edge) = match style {
            Shortcut::Hint => (MUTED, DISABLED),
            Shortcut::Button => {
                self.tile(area, CARD, EDGE);
                (TEXT, DISABLED)
            }
            Shortcut::Primary => {
                self.tile(area, ACCENT, ACCENT);
                (BACKDROP, BACKDROP)
            }
            Shortcut::Disabled => {
                self.tile(area, PANEL, EDGE);
                (DISABLED, EDGE)
            }
        };
        if let Some(label) = self.text_path(label, 14.0) {
            let (cx, cy) = area.center();
            let gap = 9.0;
            let x = cx - (key_width + gap + label.bounds().width()) / 2.0;
            let keycap = Area::new(x, cy - 12.0, key_width, 24.0);
            self.tile(keycap, BACKDROP, key_edge);
            self.centered(
                keycap.center(),
                13.0,
                key,
                if matches!(style, Shortcut::Disabled) {
                    MUTED
                } else {
                    TEXT
                },
            );
            self.draw_text_path(&label, (x + key_width + gap, cy), false, label_color, 255);
        }
    }

    fn divider(&mut self, y: f32) {
        self.fill(Area::new(94.0, y, 504.0, 1.0), EDGE, 255);
    }

    fn draw_stepper(&mut self, y: f32, label: &str, value: u8) {
        self.left((344.0, y + 15.0), 15.0, label, TEXT);
        self.button(step_button(-1, y), "−", 18.0, false);
        self.centered((540.5, y + 15.0), 18.0, &value.to_string(), TEXT);
        self.button(step_button(1, y), "+", 18.0, false);
    }

    fn draw_switch(&mut self, area: Area, enabled: bool) {
        let switch = Area::new(area.x + area.w - 37.0, area.center().1 - 9.0, 37.0, 18.0);
        self.tile(
            switch,
            if enabled { ACCENT } else { CARD },
            if enabled { ACCENT } else { EDGE },
        );
        let x = switch.x + if enabled { 27.5 } else { 9.5 };
        let mut builder = PathBuilder::new();
        builder.push_circle(x, switch.center().1, 5.0);
        if let Some(path) = builder.finish() {
            self.pixmap.fill_path(
                &path,
                &paint(if enabled { BACKDROP } else { MUTED }, 255),
                FillRule::Winding,
                self.transform,
                None,
            );
        }
    }

    fn button(&mut self, area: Area, label: &str, size: f32, selected: bool) {
        self.tile(
            area,
            if selected { ACCENT } else { CARD },
            if selected { ACCENT } else { EDGE },
        );
        self.centered(
            area.center(),
            size,
            label,
            if selected { BACKDROP } else { TEXT },
        );
    }

    fn tile(&mut self, area: Area, background: u32, edge: u32) {
        let Area { x, y, w, h } = area;
        let radius = 2.5;
        let mut path = PathBuilder::new();
        path.move_to(x + radius, y);
        path.line_to(x + w - radius, y);
        path.quad_to(x + w, y, x + w, y + radius);
        path.line_to(x + w, y + h - radius);
        path.quad_to(x + w, y + h, x + w - radius, y + h);
        path.line_to(x + radius, y + h);
        path.quad_to(x, y + h, x, y + h - radius);
        path.line_to(x, y + radius);
        path.quad_to(x, y, x + radius, y);
        path.close();
        if let Some(path) = path.finish() {
            self.pixmap.fill_path(
                &path,
                &paint(background, 255),
                FillRule::Winding,
                self.transform,
                None,
            );
            self.pixmap.stroke_path(
                &path,
                &paint(edge, 255),
                &Stroke::default(),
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

    fn text_path(&self, text: &str, size: f32) -> Option<Path> {
        let mut path = PathBuilder::new();
        let mut x = 0.0;
        for glyph in text.chars().filter_map(|ch| self.font.glyphs.get(&ch)) {
            if let Some(outline) = &glyph.path {
                let transform = Transform::from_row(size, 0.0, 0.0, size, x, 0.0);
                if let Some(outline) = outline.clone().transform(transform) {
                    path.push_path(&outline);
                }
            }
            x += size * glyph.advance;
        }
        path.finish()
    }

    fn text_transform(&self, path: &Path, point: (f32, f32), center_x: bool) -> Transform {
        // 按可见字形的边界定位，中英文混排共享整个标签的中心点。
        let bounds = path.bounds();
        let x = if center_x {
            (bounds.left() + bounds.right()) / 2.0
        } else {
            bounds.left()
        };
        let y = (bounds.top() + bounds.bottom()) / 2.0;
        self.transform.pre_translate(point.0 - x, point.1 - y)
    }

    fn draw_text_path(
        &mut self,
        path: &Path,
        point: (f32, f32),
        center_x: bool,
        rgb: u32,
        opacity: u8,
    ) {
        let transform = self.text_transform(path, point, center_x);
        self.pixmap.fill_path(
            path,
            &paint(rgb, opacity),
            FillRule::Winding,
            transform,
            None,
        );
    }

    fn centered(&mut self, point: (f32, f32), size: f32, text: &str, rgb: u32) {
        if let Some(path) = self.text_path(text, size) {
            self.draw_text_path(&path, point, true, rgb, 255);
        }
    }

    fn left(&mut self, point: (f32, f32), size: f32, text: &str, rgb: u32) {
        if let Some(path) = self.text_path(text, size) {
            self.draw_text_path(&path, point, false, rgb, 255);
        }
    }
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
