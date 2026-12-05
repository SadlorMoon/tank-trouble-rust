//! 桌面试驾的窗口、按键与固定步长驱动。

#![deny(unsafe_code)]

mod assets;
mod audio;
mod bot_pool;
mod input;
mod interpolate;
mod menus;
mod net_client;
mod render;
mod replay_player;
mod spectator_hud;

use std::cell::RefCell;
use std::error::Error;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use tank_ai::{LaikaBot, LaikaStatus, WorldThreats};
use tank_arena::{BotSpec, TtrepReplay};
use tank_core::config::{TICK_DURATION, TICK_HZ};
use tank_core::{
    encode_input, Battle, BattleSettings, CrateSettings, EquipmentKind, GameRng, Hit, MazeOptions,
    SplitMix64, TankInput, WeaponKind, MAX_TANKS,
};
use tank_net::{HostAction, SeatRole, ServerMsg};

use crate::bot_pool::{AsyncBotPool, DesktopBotSpec};
use crate::input::{KeyEvents, Keyboard};
use crate::interpolate::Snapshots;
use crate::menus::{
    resolve_bot_script, team_color_rgb, BotKind, GameMode, MatchConfig, MenuEvent, MenuKey,
    MenuOverlayState, RuntimeUiState, SlotController,
};
use crate::net_client::{merge_p1_online_input, NetConfig, NetEvent, NetSession, NetTransport};
use crate::render::{Frame, HEIGHT, WIDTH};
use crate::replay_player::ReplayPlayer;
use crate::spectator_hud::{LabelMode, ReplayBarState, SpectatorOverlay};

const DEFAULT_BOT_TIMEOUT_MS: u64 = 100;

const MAX_ACCUMULATED: Duration = Duration::from_millis(5 * tank_core::config::TICK_MILLIS);
const EXTRA_CRATE_INTERVAL: u64 = (TICK_HZ as u64) * 2;

fn laika_status_label(status: LaikaStatus) -> &'static str {
    match status {
        LaikaStatus::Idle => "待命观察",
        LaikaStatus::Pursuing => "追击敌方",
        LaikaStatus::Collecting => "抢夺道具",
        LaikaStatus::Retreating => "战术撤退",
        LaikaStatus::Dodging => "闪避弹幕",
        LaikaStatus::Recovering => "脱困调整",
        LaikaStatus::Aiming => "瞄准锁敌",
        LaikaStatus::Firing => "锁定开火!",
    }
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Local,
    VersusLaika,
    LaikaDuel,
}

fn bots_for_game_mode(mode: GameMode, settings: BattleSettings) -> Vec<Option<LaikaBot>> {
    mode.participants()
        .iter()
        .enumerate()
        .map(|(id, participant)| {
            participant
                .is_ai
                .then(|| LaikaBot::new(id, settings).with_round_start_pause())
        })
        .collect()
}

fn next_game_mode(mode: GameMode) -> GameMode {
    let choices = GameMode::CHOICES;
    let index = choices
        .iter()
        .position(|&candidate| candidate == mode)
        .unwrap_or(0);
    choices[(index + 1) % choices.len()]
}

#[cfg(test)]
impl Mode {
    #[cfg(test)]
    fn next(self) -> Self {
        match self {
            Self::Local => Self::VersusLaika,
            Self::VersusLaika => Self::LaikaDuel,
            Self::LaikaDuel => Self::Local,
        }
    }

    #[cfg(test)]
    fn label(self) -> &'static str {
        match self {
            Self::Local => "双人",
            Self::VersusLaika => "人机",
            Self::LaikaDuel => "双Laika",
        }
    }

    #[cfg(test)]
    fn bots(self, settings: BattleSettings) -> [Option<LaikaBot>; 2] {
        [
            (self == Self::LaikaDuel).then(|| LaikaBot::new(0, settings).with_round_start_pause()),
            (self != Self::Local).then(|| LaikaBot::new(1, settings).with_round_start_pause()),
        ]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RenderPacing {
    Auto,
    #[default]
    Smooth60,
    Smooth90,
    Smooth120,
    Native25,
}

impl RenderPacing {
    fn toggle(&mut self) {
        *self = match self {
            Self::Auto => Self::Smooth120,
            Self::Smooth60 => Self::Smooth90,
            Self::Smooth90 => Self::Smooth120,
            Self::Smooth120 => Self::Native25,
            Self::Native25 => Self::Smooth60,
        };
    }

    fn cycle_menu(&mut self) {
        *self = match self {
            Self::Auto => Self::Smooth120,
            Self::Smooth120 => Self::Smooth90,
            Self::Smooth90 => Self::Smooth60,
            Self::Smooth60 => Self::Native25,
            Self::Native25 => Self::Auto,
        };
    }

    fn from_menu_index(index: usize) -> Self {
        match index {
            0 => Self::Auto,
            1 => Self::Smooth120,
            2 => Self::Smooth90,
            3 => Self::Smooth60,
            _ => Self::Native25,
        }
    }

    fn menu_index(self) -> usize {
        match self {
            Self::Auto => 0,
            Self::Smooth120 => 1,
            Self::Smooth90 => 2,
            Self::Smooth60 => 3,
            Self::Native25 => 4,
        }
    }

    fn fps(self) -> usize {
        match self {
            Self::Auto => 120,
            Self::Smooth60 => 60,
            Self::Smooth90 => 90,
            Self::Smooth120 => 120,
            Self::Native25 => TICK_HZ as usize,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动高刷",
            Self::Smooth60 => "60Hz插值",
            Self::Smooth90 => "90Hz插值",
            Self::Smooth120 => "120Hz插值",
            Self::Native25 => "25Hz原生",
        }
    }

    fn rail_label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Smooth120 => "120Hz",
            Self::Smooth90 => "90Hz",
            Self::Smooth60 => "60Hz",
            Self::Native25 => "25Hz",
        }
    }

    fn alpha(self, accumulated: Duration) -> f64 {
        match self {
            Self::Auto | Self::Smooth60 | Self::Smooth90 | Self::Smooth120 => {
                accumulated.div_duration_f64(TICK_DURATION).min(1.0)
            }
            Self::Native25 => 1.0,
        }
    }
}

fn find_python_interpreter() -> Option<&'static str> {
    static PYTHON: OnceLock<Option<&'static str>> = OnceLock::new();
    *PYTHON.get_or_init(|| {
        for candidate in ["python", "python3", "py"] {
            if std::process::Command::new(candidate)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
            {
                return Some(candidate);
            }
        }
        None
    })
}

const INTERACTIVE_SLOT_COLORS: [u32; 16] = [
    0xE61919, 0x19A819, 0x1A53FF, 0xE67E22, 0x9B30FF, 0x00B8CC, 0xE62E8A, 0xC89B00,
    0x14B896, 0xFF5E52, 0x4F46E5, 0x84CC16, 0x0EA5E9, 0xE11D48, 0xD97706, 0xC026D3,
];

/// 桌面端交互主循环的统一阵容调度器：支持本地人类、内置 Rust Laika 与后台异步 Python Bot。
struct InteractiveRoster {
    config: MatchConfig,
    names: Vec<String>,
    colors: Vec<u32>,
    laika_bots: Vec<Option<LaikaBot>>,
    bot_pool: AsyncBotPool,
}

impl InteractiveRoster {
    fn from_config(
        config: MatchConfig,
        settings: BattleSettings,
        seed: u64,
        timeout: Duration,
    ) -> Self {
        let count = config.slots.len();
        let mut names = Vec::with_capacity(count);
        let mut colors = Vec::with_capacity(count);
        let mut laika_bots = Vec::with_capacity(count);
        let mut bot_pool = AsyncBotPool::new(count, timeout);

        for (slot, &ctrl) in config.slots.iter().enumerate() {
            let color = if let Some(tid) = config.custom_teams.as_ref().and_then(|t| t.get(slot)).copied() {
                team_color_rgb(tid)
            } else if config.team_2v2 {
                if slot < 2 { 0xE61919 } else { 0x1A53FF }
            } else if config.team_3v3 {
                if slot < 3 { 0xE61919 } else { 0x1A53FF }
            } else if count == 2 && slot == 1 && ctrl == SlotController::Bot(BotKind::Laika) {
                0x262626
            } else {
                INTERACTIVE_SLOT_COLORS[slot % INTERACTIVE_SLOT_COLORS.len()]
            };
            colors.push(color);

            match ctrl {
                SlotController::Human(p) => {
                    names.push(format!("玩家 {}", p + 1));
                    laika_bots.push(None);
                }
                SlotController::Bot(BotKind::Laika) => {
                    let display = if count > 2 {
                        format!("Laika {}", slot + 1)
                    } else {
                        "Laika".to_string()
                    };
                    names.push(display);
                    laika_bots.push(Some(
                        LaikaBot::new(slot, settings).with_round_start_seed(seed),
                    ));
                }
                SlotController::Bot(py_bot) => {
                    let spawned = py_bot
                        .script_rel_path()
                        .and_then(resolve_bot_script)
                        .and_then(|script| {
                            let py = find_python_interpreter()?;
                            let cmd = format!("{py} -u \"{}\"", script.display());
                            match bot_pool.spawn_slot(slot, &cmd) {
                                Ok(()) => Some(()),
                                Err(err) => {
                                    eprintln!("[menu] 启动 {} 失败，回退至 Laika: {err}", py_bot.name());
                                    None
                                }
                            }
                        })
                        .is_some();
                    if spawned {
                        names.push(py_bot.name().to_string());
                        laika_bots.push(None);
                    } else {
                        eprintln!(
                            "[menu] 未找到 {} 脚本或 Python 解释器，槽位 {} 自动回退至内置 Laika",
                            py_bot.name(),
                            slot + 1
                        );
                        names.push(format!("{}(Laika)", py_bot.name()));
                        laika_bots.push(Some(
                            LaikaBot::new(slot, settings).with_round_start_seed(seed),
                        ));
                    }
                }
            }
        }

        Self {
            config,
            names,
            colors,
            laika_bots,
            bot_pool,
        }
    }

    fn reset_laika_for_round(&mut self, settings: BattleSettings, seed: u64) {
        for (slot, bot_slot) in self.laika_bots.iter_mut().enumerate() {
            if bot_slot.is_some() {
                *bot_slot = Some(LaikaBot::new(slot, settings).with_round_start_seed(seed));
            }
        }
    }

    fn reset_laika_loadouts(&mut self) {
        for bot in self.laika_bots.iter_mut().flatten() {
            bot.reset_loadout();
        }
    }

    fn prime_subprocesses(
        &mut self,
        battle: &Battle,
        snap: &tank_core::RenderSnapshot,
        max_bullets: usize,
    ) {
        for slot in 0..self.config.slots.len() {
            if self.bot_pool.has_slot(slot) {
                self.bot_pool
                    .submit_from_battle(slot, slot, battle, snap, None, max_bullets);
            }
        }
    }

    fn has_p2_human(&self) -> bool {
        self.config
            .slots
            .iter()
            .any(|&s| matches!(s, SlotController::Human(1)))
    }

    fn has_p3_human(&self) -> bool {
        self.config
            .slots
            .iter()
            .any(|&s| matches!(s, SlotController::Human(2)))
    }

    fn has_subprocess_bots(&self) -> bool {
        (0..self.config.slots.len()).any(|s| self.bot_pool.has_slot(s))
    }

    fn has_any_ai(&self) -> bool {
        self.config.slots.iter().any(|s| !s.is_human())
    }

    fn all_ai(&self) -> bool {
        self.config.slots.iter().all(|s| !s.is_human())
    }

    fn laika_status(&self) -> Option<LaikaStatus> {
        self.laika_bots.iter().flatten().next().map(LaikaBot::status)
    }

    fn shutdown(&mut self, scores: &[u64]) {
        self.bot_pool.send_end_all(scores);
        self.bot_pool.shutdown_all();
    }
}

fn build_battle_for_match(
    prefs: &crate::menus::GamePreferences,
    cfg: &MatchConfig,
    fixed_maze_override: Option<MazeOptions>,
    seed: u64,
) -> Result<Battle, tank_core::BattleError> {
    let tank_count = cfg.slots.len().clamp(2, MAX_TANKS);
    let crates = prefs.crate_settings(cfg.brawl);
    let options = prefs.battle_settings().with_crates(crates);
    let has_custom = cfg.custom_teams.is_some();
    let maze = fixed_maze_override.or_else(|| {
        if tank_count >= 13 {
            Some(mega_maze_14x9())
        } else if tank_count >= 9 {
            Some(big_maze_12x8())
        } else if cfg.team_3v3 {
            Some(large_maze_options(seed))
        } else if cfg.large_maze || cfg.team_2v2 || has_custom || tank_count >= 4 {
            Some(brawl_large_maze())
        } else {
            None
        }
    });
    let spread = cfg.large_maze
        || cfg.team_2v2
        || cfg.team_3v3
        || has_custom
        || cfg.brawl
        || tank_count >= 4;
    let mut battle = Battle::new_configured_round(
        tank_count,
        options,
        maze,
        seed,
        spread,
        cfg.team_2v2 && !has_custom,
    )?;
    if let Some(ref teams) = cfg.custom_teams {
        if teams.len() == tank_count {
            let _ = battle.set_custom_teams(teams);
        }
    }
    prefs.configure_new_round(&mut battle, seed);
    Ok(battle)
}

fn large_maze_options(seed: u64) -> MazeOptions {
    let mut rng = SplitMix64::new(seed ^ 0x9e37_79b9_7f4a_7c15);
    MazeOptions {
        width: 10 + rng.rand_int(3),
        height: 9 + rng.rand_int(2),
        ..MazeOptions::default()
    }
}

fn brawl_large_maze() -> MazeOptions {
    MazeOptions {
        width: 10,
        height: 7,
        open_dead_ends: true,
    }
}

fn big_maze_12x8() -> MazeOptions {
    MazeOptions {
        width: 12,
        height: 8,
        open_dead_ends: true,
    }
}

fn mega_maze_14x9() -> MazeOptions {
    MazeOptions {
        width: 14,
        height: 9,
        open_dead_ends: true,
    }
}

fn parse_maze_dimensions(spec: &str) -> Option<MazeOptions> {
    let (w_str, h_str) = spec.split_once('x').or_else(|| spec.split_once('X'))?;
    let width = w_str.trim().parse::<u32>().ok()?;
    let height = h_str.trim().parse::<u32>().ok()?;
    if (4..=16).contains(&width) && (4..=12).contains(&height) {
        Some(MazeOptions {
            width,
            height,
            open_dead_ends: true,
        })
    } else {
        None
    }
}

fn parse_custom_teams(spec: &str) -> Option<Vec<u8>> {
    let teams: Vec<u8> = spec
        .split(',')
        .map(|part| part.trim().parse::<u8>().ok())
        .collect::<Option<Vec<_>>>()?;
    if !(2..=MAX_TANKS).contains(&teams.len()) {
        return None;
    }
    if teams.iter().any(|&t| t > 3) {
        return None;
    }
    let first = teams[0];
    if teams.iter().all(|&t| t == first) {
        return None;
    }
    Some(teams)
}

struct RoundRules {
    randomized: bool,
    rng: SplitMix64,
    next_crate_tick: u64,
}

impl RoundRules {
    fn new(seed: u64) -> Self {
        Self {
            randomized: false,
            rng: SplitMix64::new(seed),
            next_crate_tick: 0,
        }
    }

    fn grant_brawl_loadouts(&mut self, battle: &mut Battle) {
        let specials = WeaponKind::IMPLEMENTED_SPECIALS;
        for id in 0..battle.tanks().len() {
            if !battle.tanks()[id].is_alive() {
                continue;
            }
            let choice = self.rng.rand_int(specials.len() as u32) as usize;
            battle.debug_set_weapon(id, specials[choice]);
            battle.set_equipment(id, Some(EquipmentKind::Shield));
        }
    }

    fn spawn_initial_crates(battle: &mut Battle) {
        let target = battle.crate_settings().max_crates().min(2);
        let mut spawned = 0usize;
        for _ in 0..8 {
            if spawned >= target {
                break;
            }
            if battle.debug_spawn_crate() {
                spawned += 1;
            }
        }
    }

    fn start_round(&mut self, battle: &mut Battle) {
        battle.set_brawl_shield(self.randomized);
        self.next_crate_tick = battle.tick();
        if !self.randomized {
            return;
        }
        self.grant_brawl_loadouts(battle);
        Self::spawn_initial_crates(battle);
        self.next_crate_tick = battle.tick() + EXTRA_CRATE_INTERVAL;
    }

    fn activate_mid_round(&mut self, battle: &mut Battle) {
        battle.set_brawl_shield(true);
        if !battle.phase().frozen() {
            self.grant_brawl_loadouts(battle);
            battle.debug_spawn_crate();
        }
        self.next_crate_tick = battle.tick() + EXTRA_CRATE_INTERVAL;
    }

    fn spawn_crate_if_due(&mut self, battle: &mut Battle) {
        if self.randomized && !battle.phase().frozen() && battle.tick() >= self.next_crate_tick {
            battle.debug_spawn_crate();
            self.next_crate_tick = battle.tick() + EXTRA_CRATE_INTERVAL;
        }
    }
}

fn window_title_text(
    mode_label: &str,
    pacing: RenderPacing,
    randomized: bool,
    muted: bool,
) -> String {
    let round = if randomized {
        "护盾道具乱斗·全伤2次"
    } else {
        "标准开局"
    };
    let sound = if muted { "静音" } else { "音效开" };
    format!(
        "坦克对战 [{mode_label}] [{}] [{round}] [{sound}] | P/Tab探针 N切模式 V皮肤 F/F4帧率 B乱斗 U静音 G菜单 T设置 R重开",
        pacing.label()
    )
}

#[cfg(test)]
fn window_title(mode: Mode, pacing: RenderPacing, randomized: bool, muted: bool) -> String {
    window_title_text(mode.label(), pacing, randomized, muted)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LaunchConfig {
    mode: GameMode,
    seed: Option<u64>,
    pacing: RenderPacing,
    classic_ai_pool: bool,
    is_3v3: bool,
    team_2v2: bool,
    custom_teams: Option<Vec<u8>>,
    fixed_maze: Option<MazeOptions>,
    spread_spawns: bool,
    brawl: bool,
    bench_render: bool,
    connect_url: Option<String>,
    room_id: String,
    player_name: String,
    names: Vec<String>,
    bots: Vec<DesktopBotSpec>,
    bot_errors: Vec<String>,
    replay_path: Option<PathBuf>,
    record_replay_path: Option<PathBuf>,
    bot_timeout_ms: u64,
    spectate: bool,
    host_start: bool,
    add_laika: u8,
    headless_net_ticks: Option<u64>,
}

impl LaunchConfig {
    fn net_config(&self) -> Option<NetConfig> {
        let url = self.connect_url.as_ref()?.clone();
        Some(NetConfig {
            url,
            room_id: self.room_id.clone(),
            player_name: self.player_name.clone(),
            role: if self.spectate {
                SeatRole::Spectator
            } else if !self.bots.is_empty() {
                SeatRole::BotBridge
            } else {
                SeatRole::Human
            },
            host_auto_start: self.host_start,
            add_laika_count: self.add_laika,
            reconnect_token: None,
            host_seed: self.seed,
        })
    }

    fn cricket_names(&self) -> Vec<String> {
        self.bots
            .iter()
            .enumerate()
            .map(|(slot, spec)| {
                self.names
                    .get(slot)
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| spec.default_name(slot))
            })
            .collect()
    }
}

fn parse_launch_config<I, S>(args: I) -> LaunchConfig
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut cfg = LaunchConfig {
        mode: GameMode::LocalTwo,
        seed: None,
        pacing: RenderPacing::default(),
        classic_ai_pool: false,
        is_3v3: false,
        team_2v2: false,
        custom_teams: None,
        fixed_maze: None,
        spread_spawns: false,
        brawl: false,
        bench_render: false,
        connect_url: None,
        room_id: "lobby".to_string(),
        player_name: "Player".to_string(),
        names: Vec::new(),
        bots: Vec::new(),
        bot_errors: Vec::new(),
        replay_path: None,
        record_replay_path: None,
        bot_timeout_ms: DEFAULT_BOT_TIMEOUT_MS,
        spectate: false,
        host_start: false,
        add_laika: 0,
        headless_net_ticks: None,
    };
    let mut iter = args.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        let s = arg.as_ref();
        if s == "--3v3" {
            cfg.mode = GameMode::TeamThree;
            cfg.is_3v3 = true;
        } else if s == "--2v2" || s == "--team-2v2" {
            cfg.team_2v2 = true;
        } else if s == "--teams" {
            if let Some(val) = iter.next() {
                if let Some(teams) = parse_custom_teams(val.as_ref()) {
                    cfg.custom_teams = Some(teams);
                }
            }
        } else if let Some(val) = s.strip_prefix("--teams=") {
            if let Some(teams) = parse_custom_teams(val) {
                cfg.custom_teams = Some(teams);
            }
        } else if s == "--spread-spawns" {
            cfg.spread_spawns = true;
        } else if s == "--maze" {
            if let Some(val) = iter.next() {
                if let Some(maze) = parse_maze_dimensions(val.as_ref()) {
                    cfg.fixed_maze = Some(maze);
                }
            }
        } else if let Some(val) = s.strip_prefix("--maze=") {
            if let Some(maze) = parse_maze_dimensions(val) {
                cfg.fixed_maze = Some(maze);
            }
        } else if s == "--brawl" || s == "--items" {
            cfg.brawl = true;
        } else if s == "--25hz" || s == "--native-25hz" || s == "--fps=25" {
            cfg.pacing = RenderPacing::Native25;
        } else if s == "--60hz" || s == "--fps=60" {
            cfg.pacing = RenderPacing::Smooth60;
        } else if s == "--90hz" || s == "--fps=90" {
            cfg.pacing = RenderPacing::Smooth90;
        } else if s == "--120hz" || s == "--fps=120" {
            cfg.pacing = RenderPacing::Smooth120;
        } else if s == "--bench-render" {
            cfg.bench_render = true;
        } else if s == "--classic-ai-pool" {
            cfg.classic_ai_pool = true;
        } else if s == "--laika-2" {
            cfg.mode = GameMode::LaikaDuel;
        } else if s == "--laika-3" {
            cfg.mode = GameMode::LaikaTriple;
        } else if s == "--ai-ffa" {
            let count = iter.next().map(|v| v.as_ref().to_string());
            cfg.mode = match count.as_deref() {
                Some("3") => GameMode::LaikaTriple,
                _ => GameMode::LaikaDuel,
            };
        } else if let Some(val) = s.strip_prefix("--ai-ffa=") {
            cfg.mode = match val {
                "3" => GameMode::LaikaTriple,
                _ => GameMode::LaikaDuel,
            };
        } else if s == "--seed" {
            if let Some(val) = iter.next() {
                cfg.seed = val.as_ref().parse::<u64>().ok();
            }
        } else if let Some(val) = s.strip_prefix("--seed=") {
            cfg.seed = val.parse::<u64>().ok();
        } else if s == "--connect" {
            if let Some(val) = iter.next() {
                cfg.connect_url = Some(val.as_ref().to_string());
            }
        } else if let Some(val) = s.strip_prefix("--connect=") {
            cfg.connect_url = Some(val.to_string());
        } else if s == "--room" {
            if let Some(val) = iter.next() {
                cfg.room_id = val.as_ref().to_string();
            }
        } else if let Some(val) = s.strip_prefix("--room=") {
            cfg.room_id = val.to_string();
        } else if s == "--name" {
            if let Some(val) = iter.next() {
                let name = val.as_ref().to_string();
                cfg.player_name = name.clone();
                cfg.names.push(name);
            }
        } else if let Some(val) = s.strip_prefix("--name=") {
            let name = val.to_string();
            cfg.player_name = name.clone();
            cfg.names.push(name);
        } else if s == "--bot" {
            if let Some(val) = iter.next() {
                match DesktopBotSpec::parse(val.as_ref()) {
                    Ok(spec) => cfg.bots.push(spec),
                    Err(err) => cfg.bot_errors.push(err),
                }
            }
        } else if let Some(val) = s.strip_prefix("--bot=") {
            match DesktopBotSpec::parse(val) {
                Ok(spec) => cfg.bots.push(spec),
                Err(err) => cfg.bot_errors.push(err),
            }
        } else if s == "--replay" {
            if let Some(val) = iter.next() {
                cfg.replay_path = Some(PathBuf::from(val.as_ref()));
            }
        } else if let Some(val) = s.strip_prefix("--replay=") {
            cfg.replay_path = Some(PathBuf::from(val));
        } else if s == "--record-replay" {
            if let Some(val) = iter.next() {
                cfg.record_replay_path = Some(PathBuf::from(val.as_ref()));
            }
        } else if let Some(val) = s.strip_prefix("--record-replay=") {
            cfg.record_replay_path = Some(PathBuf::from(val));
        } else if s == "--bot-timeout-ms" {
            if let Some(val) = iter.next() {
                if let Ok(ms) = val.as_ref().parse::<u64>() {
                    cfg.bot_timeout_ms = ms.max(1);
                }
            }
        } else if let Some(val) = s.strip_prefix("--bot-timeout-ms=") {
            if let Ok(ms) = val.parse::<u64>() {
                cfg.bot_timeout_ms = ms.max(1);
            }
        } else if s == "--spectate" {
            cfg.spectate = true;
        } else if s == "--host-start" {
            cfg.host_start = true;
        } else if s == "--add-laika" {
            if let Some(val) = iter.next() {
                cfg.add_laika = val.as_ref().parse::<u8>().unwrap_or(0);
            }
        } else if let Some(val) = s.strip_prefix("--add-laika=") {
            cfg.add_laika = val.parse::<u8>().unwrap_or(0);
        } else if s == "--headless-net" {
            if let Some(val) = iter.next() {
                cfg.headless_net_ticks = val.as_ref().parse::<u64>().ok();
            }
        } else if let Some(val) = s.strip_prefix("--headless-net=") {
            cfg.headless_net_ticks = val.parse::<u64>().ok();
        }
    }
    cfg
}

fn run_render_bench(pacing: RenderPacing, seed: u64) -> Result<(), Box<dyn Error>> {
    const BENCH_TICKS: usize = 180;
    let _ = run_render_bench_ticks(pacing, seed, BENCH_TICKS)?;
    Ok(())
}

fn run_render_bench_ticks(
    pacing: RenderPacing,
    seed: u64,
    ticks: usize,
) -> Result<(usize, crate::render::RenderBenchStats), Box<dyn Error>> {
    let mode = GameMode::LaikaTriple;
    let mut menu = MenuOverlayState::default();
    let settings = BattleSettings::default();
    let mut battle = menu.preferences().new_random_battle(mode, None, seed)?;
    let mut rules = RoundRules::new(seed.rotate_left(1));
    rules.randomized = true;
    rules.start_round(&mut battle);
    let mut bots = bots_for_game_mode(mode, settings);
    let mut snapshots = Snapshots::new(&battle);
    menu.start_match(mode, snapshots.current());
    let mut frame = Frame::new()?;
    frame.bench_stats = Some(crate::render::RenderBenchStats::default());
    let out_sz = (WIDTH * 2, HEIGHT * 2);
    let target_fps = pacing.fps();
    let logic_hz = TICK_HZ as usize;
    let bench_start = Instant::now();
    let mut sim_elapsed = Duration::ZERO;
    let mut total_drawn = 0usize;

    for tick_idx in 0..ticks {
        let sim_t0 = Instant::now();
        let tank_count = battle.tanks().len();
        let mut inputs = vec![tank_core::TankInput::default(); tank_count];
        if !battle.phase().frozen() {
            let snap = snapshots.current();
            for (input, bot) in inputs.iter_mut().zip(&mut bots) {
                if let Some(bot) = bot {
                    *input = bot.input(battle.maze(), snap);
                }
            }
        }
        battle.step(&inputs)?;
        if battle.round_number() != snapshots.current().round_number() {
            rules.start_round(&mut battle);
            bots = bots_for_game_mode(mode, settings);
        } else {
            rules.spawn_crate_if_due(&mut battle);
        }
        snapshots.advance(&battle);
        menu.observe_snapshot(snapshots.current());
        sim_elapsed += sim_t0.elapsed();

        let laika_status = bots.iter().flatten().next().map(LaikaBot::status);
        let frame_start = tick_idx * target_fps / logic_hz;
        let frame_end = ((tick_idx + 1) * target_fps / logic_hz).max(frame_start + 1);
        for f_idx in frame_start..frame_end {
            let alpha = match pacing {
                RenderPacing::Native25 => 1.0,
                _ => {
                    let t = (f_idx as f64) * (logic_hz as f64) / (target_fps as f64);
                    (t - tick_idx as f64).clamp(0.0, 1.0)
                }
            };
            frame.draw_with_menu(
                snapshots.frame(alpha),
                false,
                laika_status,
                Some(&menu),
                out_sz,
            )?;
            total_drawn += 1;
        }
    }

    let total_ms = bench_start.elapsed().as_secs_f64() * 1000.0;
    let sim_ms = sim_elapsed.as_secs_f64() * 1000.0;
    let render_ms = (total_ms - sim_ms).max(0.0);
    let ms_per_frame = render_ms / total_drawn.max(1) as f64;
    let fps = 1000.0 / ms_per_frame.max(1e-6);
    println!(
        "RenderBench {}x{} ({} ticks, {} frames @{}): total={:.1}ms sim={:.1}ms render={:.1}ms ({:.2} ms/frame, {:.1} FPS)",
        out_sz.0,
        out_sz.1,
        ticks,
        total_drawn,
        pacing.label(),
        total_ms,
        sim_ms,
        render_ms,
        ms_per_frame,
        fps
    );
    let stats = frame.bench_stats.unwrap_or_default();
    if stats.frames > 0 {
        let f = stats.frames as f64;
        let ms = |ns: u64| ns as f64 / 1e6 / f;
        println!(
            "  breakdown (ms/f): vfx_upd={:.2} bg={:.2} g_clouds={:.2} spr+ray={:.2} shields={:.2} part+cl={:.2} proj+las={:.2} hud={:.2} menu={:.2} pack={:.2} | avg clouds={:.0} sparks={:.0} projs={:.0}",
            ms(stats.vfx_update_ns),
            ms(stats.bg_copy_ns),
            ms(stats.clouds_ns),
            ms(stats.sprites_ns),
            ms(stats.shields_ns),
            ms(stats.particles_other_ns),
            ms(stats.projectiles_ns),
            ms(stats.hud_ns),
            ms(stats.menu_ns),
            ms(stats.pack_ns),
            stats.cloud_count as f64 / f,
            stats.spark_count as f64 / f,
            stats.proj_count as f64 / f,
        );
    }
    Ok((total_drawn, stats))
}

enum OnlineBotDriver {
    Subprocess(AsyncBotPool),
    Laika(Option<LaikaBot>),
    Dummy,
}

impl OnlineBotDriver {
    fn new(spec: &DesktopBotSpec, timeout: Duration) -> Result<Self, String> {
        match spec {
            DesktopBotSpec::Arena(BotSpec::Command(cmd)) => {
                let mut pool = AsyncBotPool::new(1, timeout);
                pool.spawn_slot(0, cmd)?;
                Ok(Self::Subprocess(pool))
            }
            DesktopBotSpec::Arena(
                BotSpec::Master | BotSpec::Sniper | BotSpec::Rusher | BotSpec::Trapper,
            ) => {
                let kind = spec.embedded_kind().expect("embedded bot kind");
                let mut pool = AsyncBotPool::new(1, timeout);
                pool.spawn_embedded_slot(0, kind)?;
                Ok(Self::Subprocess(pool))
            }
            DesktopBotSpec::Arena(BotSpec::Laika) => Ok(Self::Laika(None)),
            DesktopBotSpec::Arena(BotSpec::Dummy) | DesktopBotSpec::Human => Ok(Self::Dummy),
        }
    }

    fn on_tick_update(&mut self, session: &NetSession, full_snapshot: &tank_core::RenderSnapshot) {
        let Some(battle) = session.battle() else {
            return;
        };
        let slot = usize::from(session.your_slot().unwrap_or(0));
        let max_bullets = usize::from(session.room_config().max_bullets.min(10));
        match self {
            Self::Subprocess(pool) => {
                pool.submit_from_battle(0, slot, battle, full_snapshot, None, max_bullets);
            }
            Self::Laika(bot_slot) => {
                if bot_slot.is_none() {
                    let settings = session.room_config().to_battle_options().battle;
                    *bot_slot = Some(LaikaBot::new(slot, settings));
                }
            }
            Self::Dummy => {}
        }
    }

    fn next_input(
        &mut self,
        session: &NetSession,
        full_snapshot: &tank_core::RenderSnapshot,
        wait: Duration,
    ) -> (TankInput, Option<String>) {
        match self {
            Self::Subprocess(pool) => pool.poll_action_wait(0, wait),
            Self::Laika(bot_slot) => {
                let Some(battle) = session.battle() else {
                    return (TankInput::default(), None);
                };
                let slot = usize::from(session.your_slot().unwrap_or(0));
                let settings = session.room_config().to_battle_options().battle;
                let bot = bot_slot.get_or_insert_with(|| LaikaBot::new(slot, settings));
                let visible = full_snapshot.visible_for(None);
                let input = bot.input(battle.maze(), &visible);
                (input, Some(laika_status_label(bot.status()).to_string()))
            }
            Self::Dummy => (TankInput::default(), None),
        }
    }

    fn shutdown(&mut self, session: &NetSession) {
        if let Self::Subprocess(pool) = self {
            let scores: Vec<u64> = session
                .battle()
                .map(|b| b.snapshot().tanks().iter().map(|t| t.score).collect())
                .unwrap_or_default();
            pool.send_end_all(&scores);
            pool.shutdown_all();
        }
    }
}

fn run_headless_net(
    config: NetConfig,
    target_ticks: u64,
    bridge_bot: Option<DesktopBotSpec>,
    bot_timeout: Duration,
) -> Result<(), Box<dyn Error>> {
    let mut bot_driver = match bridge_bot.as_ref() {
        Some(spec) => Some(OnlineBotDriver::new(spec, bot_timeout)?),
        None => None,
    };
    let transport = NetTransport::connect(config.url.clone());
    let mut session = NetSession::new(config);
    let start = Instant::now();
    let timeout = Duration::from_secs(30);
    let mut next_input_at = Instant::now();

    loop {
        let now_ms = start.elapsed().as_millis() as u64;
        while let Some(event) = transport.try_recv() {
            match event {
                NetEvent::Connected => session.on_connected(),
                NetEvent::Disconnected(reason) => session.on_disconnected(reason),
                NetEvent::DecodeError(err) => eprintln!("[net] 解码错误: {err}"),
                NetEvent::Message(msg) => {
                    let upd = session.handle_server_msg(msg, now_ms);
                    if let Some(err) = session.take_last_error() {
                        eprintln!("[net] {err}");
                    }
                    if (upd.battle_reset || upd.snapshot_restored || upd.tick_advanced)
                        && session.in_match()
                    {
                        if let (Some(driver), Some(battle)) =
                            (bot_driver.as_mut(), session.battle())
                        {
                            let snap = battle.snapshot();
                            driver.on_tick_update(&session, &snap);
                        }
                    }
                }
            }
        }
        session.poll_periodic_ping(now_ms);
        if session.in_match() && Instant::now() >= next_input_at {
            let input = if let (Some(driver), Some(battle)) =
                (bot_driver.as_mut(), session.battle())
            {
                let snap = battle.snapshot();
                driver
                    .next_input(&session, &snap, Duration::from_millis(12))
                    .0
            } else {
                TankInput::default()
            };
            session.send_local_input(input);
            next_input_at = Instant::now() + TICK_DURATION;
        }
        for msg in session.drain_outbox() {
            let _ = transport.send(msg);
        }

        let done = if target_ticks == 0 {
            session.is_connected_ready()
        } else {
            session.ticks_processed() >= target_ticks
        };
        if done || session.is_disconnected() || start.elapsed() >= timeout {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }

    if let Some(driver) = bot_driver.as_mut() {
        driver.shutdown(&session);
    }
    println!("{}", session.headless_summary_json());
    let reached = if target_ticks == 0 {
        session.is_connected_ready()
    } else {
        session.ticks_processed() >= target_ticks
    };
    if reached {
        Ok(())
    } else {
        Err("无头联机未在超时前完成目标 tick".into())
    }
}

fn run_windowed_net(
    config: NetConfig,
    mut pacing: RenderPacing,
    seed: u64,
    bridge_bot: Option<DesktopBotSpec>,
    bot_timeout: Duration,
) -> Result<(), Box<dyn Error>> {
    let default_overlay_active =
        config.role == SeatRole::Spectator || config.role == SeatRole::BotBridge;
    let mut bot_driver = match bridge_bot.as_ref() {
        Some(spec) => Some(OnlineBotDriver::new(spec, bot_timeout)?),
        None => None,
    };
    let transport = NetTransport::connect(config.url.clone());
    let mut session = NetSession::new(config);
    let preview_battle = Battle::new_random_round(2, BattleSettings::default(), None, seed)?;
    let mut snapshots = Snapshots::new(&preview_battle);
    let mut audio = audio::AudioEngine::new(std::path::Path::new("."));
    let (width, height) = initial_window_size();
    let initial_title = session.window_title(pacing.label(), audio.is_muted());
    let mut window = Window::new(
        &initial_title,
        width,
        height,
        WindowOptions {
            resize: true,
            ..WindowOptions::default()
        },
    )?;
    #[cfg(target_os = "windows")]
    window_focus::install(&window)?;
    window.set_background_color(255, 255, 255);
    window.set_target_fps(pacing.fps());
    let mut frame = Frame::new()?;
    let keyboard = Rc::new(RefCell::new(Keyboard::default()));
    window.set_input_callback(Box::new(KeyEvents(Rc::clone(&keyboard))));
    let mut show_probes = false;
    let mut overlay = SpectatorOverlay::new(Vec::new(), default_overlay_active);
    let mut overlay_enabled = default_overlay_active;
    let mut last_title = initial_title;
    let start = Instant::now();
    let mut last_frame = start;
    let mut since_last_tick = Duration::ZERO;
    let mut input_accum = Duration::ZERO;

    while window.is_open() {
        let now = Instant::now();
        let dt = now - last_frame;
        last_frame = now;
        since_last_tick = since_last_tick.saturating_add(dt).min(TICK_DURATION);
        input_accum = input_accum.saturating_add(dt).min(MAX_ACCUMULATED);
        overlay.advance_time(dt.as_secs_f32());
        let now_ms = start.elapsed().as_millis() as u64;
        let size = window.get_size();
        #[cfg(target_os = "windows")]
        let interrupted = window_focus::take_interruption();
        #[cfg(not(target_os = "windows"))]
        let interrupted = false;

        while let Some(event) = transport.try_recv() {
            match event {
                NetEvent::Connected => session.on_connected(),
                NetEvent::Disconnected(reason) => session.on_disconnected(reason),
                NetEvent::DecodeError(err) => eprintln!("[net] 解码错误: {err}"),
                NetEvent::Message(msg) => {
                    let is_tick = matches!(msg, ServerMsg::TickBroadcast(_));
                    let need_before = is_tick && session.in_match();
                    let before_snap = need_before.then(|| snapshots.current().clone());
                    let upd = session.handle_server_msg(msg, now_ms);
                    if let Some(err) = session.take_last_error() {
                        eprintln!("[net] {err}");
                    }
                    if upd.lobby_changed {
                        let seat_names: Vec<String> = session
                            .seats()
                            .iter()
                            .map(|s| s.name.clone())
                            .collect();
                        if !seat_names.is_empty() {
                            overlay.set_names(seat_names);
                        }
                    }
                    if upd.battle_reset || upd.snapshot_restored {
                        if let Some(battle) = session.battle() {
                            snapshots = Snapshots::new(battle);
                            if upd.battle_reset {
                                audio.reset();
                                overlay.clear_trails();
                            }
                            keyboard.borrow_mut().reset();
                            since_last_tick = Duration::ZERO;
                            if let Some(driver) = bot_driver.as_mut() {
                                driver.on_tick_update(&session, snapshots.current());
                            }
                        }
                    } else if upd.tick_advanced {
                        if let Some(battle) = session.battle() {
                            let prev_round = snapshots.current().round_number();
                            snapshots.advance(battle);
                            if snapshots.current().round_number() != prev_round {
                                overlay.clear_trails();
                            }
                            overlay.record_trails(snapshots.current());
                            if let Some(ref before) = before_snap {
                                if !session.last_tick_hits().is_empty() {
                                    overlay.record_hits(
                                        before,
                                        snapshots.current(),
                                        session.last_tick_hits(),
                                    );
                                }
                                if audio.status() != audio::QueueStatus::Disabled
                                    && !audio.is_muted()
                                {
                                    audio::observe_battle_audio(
                                        &mut audio,
                                        before,
                                        snapshots.current(),
                                        session.last_tick_inputs(),
                                    );
                                }
                            }
                            if let Some(driver) = bot_driver.as_mut() {
                                driver.on_tick_update(&session, snapshots.current());
                            }
                            since_last_tick = Duration::ZERO;
                        }
                    }
                }
            }
        }

        let lobby_space_pressed =
            !session.in_match() && window.is_key_pressed(Key::Space, KeyRepeat::No);
        if window.is_key_pressed(Key::L, KeyRepeat::No) {
            overlay_enabled = true;
            overlay.label_mode.cycle();
        }
        if window.is_key_pressed(Key::X, KeyRepeat::No) {
            overlay_enabled = true;
            overlay.show_trails = !overlay.show_trails;
        }
        {
            let mut keys = keyboard.borrow_mut();
            keys.set_window_active(
                window.is_active() && size.0 != 0 && size.1 != 0,
                interrupted,
                held_keys,
            );
            keys.set_menu_open(false);
            keys.set_round_frozen(
                !session.in_match() || session.battle().is_some_and(|b| b.phase().frozen()),
            );
            if keys.take_press(Key::Escape) {
                break;
            }
            if keys.take_press(Key::P) | keys.take_press(Key::Tab) {
                show_probes = !show_probes;
            }
            if keys.take_toggle(Key::V) {
                frame.toggle_skin();
            }
            if keys.take_toggle(Key::F) | keys.take_toggle(Key::F4) {
                pacing.toggle();
                window.set_target_fps(pacing.fps());
            }
            if keys.take_toggle(Key::U) {
                audio.set_muted(!audio.is_muted());
            }
            if !session.in_match() {
                if keys.take_press(Key::B) && session.send_host_action(HostAction::AddLaika) {
                    audio.play(audio::SoundEvent::UiClick);
                }
                if (keys.take_press(Key::Enter) || lobby_space_pressed)
                    && session.send_host_action(HostAction::StartMatch { seed: None })
                {
                    audio.play(audio::SoundEvent::UiClick);
                }
            } else if keys.take_press(Key::R)
                && session.send_host_action(HostAction::RestartRound)
            {
                audio.play(audio::SoundEvent::UiClick);
            }
            keys.clear_sandbox();
        }

        while input_accum >= TICK_DURATION {
            input_accum -= TICK_DURATION;
            let pair = keyboard.borrow_mut().next_tick_for(2);
            if session.in_match() {
                if let Some(driver) = bot_driver.as_mut() {
                    let (bot_input, thought) =
                        driver.next_input(&session, snapshots.current(), Duration::ZERO);
                    if let Some(slot) = session.your_slot() {
                        overlay.set_thought(usize::from(slot), thought);
                    }
                    session.send_local_input(bot_input);
                } else {
                    let merged = merge_p1_online_input(pair[0], pair[1]);
                    session.send_local_input(merged);
                }
            }
        }

        session.poll_periodic_ping(now_ms);
        for msg in session.drain_outbox() {
            let _ = transport.send(msg);
        }

        let title = session.window_title(pacing.label(), audio.is_muted());
        if title != last_title {
            window.set_title(&title);
            last_title = title;
        }

        if size.0 == 0 || size.1 == 0 {
            let (width, height) = frame.size();
            if width == 0 {
                window.update_with_buffer(&[0xFFFFFF], 1, 1)?;
            } else {
                window.update_with_buffer(frame.pixels(), width, height)?;
            }
            continue;
        }
        let alpha = if session.in_match() {
            pacing.alpha(since_last_tick)
        } else {
            1.0
        };
        let active_overlay = (overlay_enabled && session.in_match()).then_some(&overlay);
        frame.render_with_spectator(
            snapshots.frame(alpha),
            show_probes,
            None,
            None,
            active_overlay,
            size,
        )?;
        window.update_with_buffer(frame.pixels(), size.0, size.1)?;
    }
    if let Some(driver) = bot_driver.as_mut() {
        driver.shutdown(&session);
    }
    Ok(())
}

fn replay_window_title(player: &ReplayPlayer, pacing: RenderPacing, muted: bool) -> String {
    let sound = if muted { "静音" } else { "音效开" };
    if let Some(slot) = player.takeover_slot() {
        let origin = player.takeover_origin_tick().unwrap_or(0);
        format!(
            "坦克对战 [残局接管 P{} | 原Tick {}] [{}] [{sound}] | WASD/方向键+空格 C切车 Backspace返回 L名牌 X轨迹 F4帧率 U静音",
            slot + 1,
            origin,
            pacing.label()
        )
    } else {
        let state = if player.is_paused() { "暂停" } else { "播放" };
        format!(
            "坦克对战 [录像回放 {state} {} | Tick {}/{}] [{}] [{sound}] | Space暂停 [/]倍速 L名牌 X轨迹 G残局接管 Backspace返回 F4帧率 U静音",
            player.speed_label(),
            player.current_tick(),
            player.total_ticks(),
            pacing.label()
        )
    }
}

fn cricket_window_title(
    tank_count: usize,
    team_2v2: bool,
    paused: bool,
    recording: bool,
    brawl: bool,
    pacing: RenderPacing,
    muted: bool,
) -> String {
    let sound = if muted { "静音" } else { "音效开" };
    let state = if paused { "暂停" } else { "赛博斗蛐蛐" };
    let format_tag = if team_2v2 {
        "2v2团队".to_string()
    } else {
        format!("{tank_count}P")
    };
    let rules = if brawl {
        "护盾道具乱斗·全伤2次"
    } else {
        "标准斗蛐蛐"
    };
    let rec = if recording { " [REC]" } else { "" };
    format!(
        "坦克对战 [{state} {format_tag}] [{rules}]{rec} [{}] [{sound}] | Space暂停 B乱斗 C刷箱 L悬标 X轨迹 R重开 F4帧率 U静音",
        pacing.label()
    )
}

fn run_replay(replay_path: PathBuf, mut pacing: RenderPacing) -> Result<(), Box<dyn Error>> {
    let mut player = ReplayPlayer::load_file(&replay_path)?;
    let mut snapshots = Snapshots::new(player.battle());
    let mut audio = audio::AudioEngine::new(std::path::Path::new("."));
    let (width, height) = initial_window_size();
    let initial_title = replay_window_title(&player, pacing, audio.is_muted());
    let mut window = Window::new(
        &initial_title,
        width,
        height,
        WindowOptions {
            resize: true,
            ..WindowOptions::default()
        },
    )?;
    #[cfg(target_os = "windows")]
    window_focus::install(&window)?;
    window.set_background_color(255, 255, 255);
    window.set_target_fps(pacing.fps());

    let mut frame = Frame::new()?;
    let keyboard = Rc::new(RefCell::new(Keyboard::default()));
    window.set_input_callback(Box::new(KeyEvents(Rc::clone(&keyboard))));
    let mut overlay = SpectatorOverlay::new(player.names(), true);
    let mut show_probes = false;
    let mut last_title = initial_title;
    let mut last_mouse_down = false;
    let mut last = Instant::now();
    let mut accumulated = Duration::ZERO;

    while window.is_open() {
        let now = Instant::now();
        let dt = now - last;
        last = now;
        overlay.advance_time(dt.as_secs_f32());
        let size = window.get_size();
        #[cfg(target_os = "windows")]
        let interrupted = window_focus::take_interruption();
        #[cfg(not(target_os = "windows"))]
        let interrupted = false;

        // Mouse click-to-seek on the bottom replay timeline track (outside takeover).
        if size.0 > 0 && size.1 > 0 {
            let mouse_down = window.get_mouse_down(MouseButton::Left);
            if mouse_down && !last_mouse_down && !player.is_takeover() {
                if let Some((mx, my)) = window.get_mouse_pos(MouseMode::Clamp) {
                    let pt = Frame::stage_point((mx, my), size);
                    if let Some(target_tick) = SpectatorOverlay::replay_bar_hit_test(
                        pt.x as f32,
                        pt.y as f32,
                        player.total_ticks(),
                    ) {
                        player.seek(target_tick)?;
                        snapshots = Snapshots::new(player.battle());
                        audio.reset();
                        overlay.clear_trails();
                        overlay.clear_kill_feed();
                        accumulated = Duration::ZERO;
                    }
                }
            }
            last_mouse_down = mouse_down;
        }

        if window.is_key_pressed(Key::Escape, KeyRepeat::No) {
            break;
        }
        if window.is_key_pressed(Key::P, KeyRepeat::No)
            || window.is_key_pressed(Key::Tab, KeyRepeat::No)
        {
            show_probes = !show_probes;
        }
        if window.is_key_pressed(Key::V, KeyRepeat::No) {
            frame.toggle_skin();
        }
        if window.is_key_pressed(Key::F, KeyRepeat::No)
            || window.is_key_pressed(Key::F4, KeyRepeat::No)
        {
            pacing.toggle();
            window.set_target_fps(pacing.fps());
        }
        if window.is_key_pressed(Key::U, KeyRepeat::No) {
            audio.set_muted(!audio.is_muted());
        }
        if window.is_key_pressed(Key::L, KeyRepeat::No) {
            overlay.label_mode.cycle();
        }
        if window.is_key_pressed(Key::X, KeyRepeat::No) {
            overlay.show_trails = !overlay.show_trails;
        }

        if player.is_takeover() {
            if window.is_key_pressed(Key::Backspace, KeyRepeat::No) {
                player.cancel_takeover()?;
                snapshots = Snapshots::new(player.battle());
                audio.reset();
                audio.play(audio::SoundEvent::UiClick);
                keyboard.borrow_mut().reset();
                overlay.clear_trails();
                overlay.clear_kill_feed();
                accumulated = Duration::ZERO;
            } else if window.is_key_pressed(Key::C, KeyRepeat::No) {
                player.cycle_takeover_slot();
                audio.play(audio::SoundEvent::UiClick);
            }
        } else {
            if window.is_key_pressed(Key::Space, KeyRepeat::No) {
                player.toggle_pause();
                accumulated = Duration::ZERO;
            }
            if window.is_key_pressed(Key::LeftBracket, KeyRepeat::No) {
                player.speed_down();
            }
            if window.is_key_pressed(Key::RightBracket, KeyRepeat::No) {
                player.speed_up();
            }
            for (tier, key) in [
                (0, Key::Key1),
                (1, Key::Key2),
                (2, Key::Key3),
                (3, Key::Key4),
                (4, Key::Key5),
            ] {
                if window.is_key_pressed(key, KeyRepeat::No) {
                    player.set_speed_tier(tier);
                }
            }
            if window.is_key_pressed(Key::Home, KeyRepeat::No) {
                player.seek(0)?;
                snapshots = Snapshots::new(player.battle());
                audio.reset();
                overlay.clear_trails();
                overlay.clear_kill_feed();
                accumulated = Duration::ZERO;
            }
            if window.is_key_pressed(Key::End, KeyRepeat::No) {
                player.seek(player.total_ticks())?;
                snapshots = Snapshots::new(player.battle());
                audio.reset();
                overlay.clear_trails();
                overlay.clear_kill_feed();
                accumulated = Duration::ZERO;
            }
            if window.is_key_pressed(Key::Left, KeyRepeat::No) {
                let delta = if player.is_paused() { 1 } else { 10 };
                player.step_backward(delta)?;
                snapshots = Snapshots::new(player.battle());
                audio.reset();
                overlay.clear_trails();
                overlay.clear_kill_feed();
                accumulated = Duration::ZERO;
            }
            if window.is_key_pressed(Key::Right, KeyRepeat::No) {
                let before = snapshots.current().clone();
                let step = player.step_forward()?;
                if step.advanced {
                    snapshots.advance(player.battle());
                    overlay.record_trails(snapshots.current());
                    if !step.hits.is_empty() {
                        overlay.record_hits(&before, snapshots.current(), &step.hits);
                    }
                    if audio.status() != audio::QueueStatus::Disabled && !audio.is_muted() {
                        audio::observe_battle_audio(
                            &mut audio,
                            &before,
                            snapshots.current(),
                            &step.inputs,
                        );
                    }
                }
                accumulated = Duration::ZERO;
            }
            if window.is_key_pressed(Key::G, KeyRepeat::No) {
                player.start_takeover(None)?;
                keyboard.borrow_mut().reset();
                accumulated = Duration::ZERO;
                audio.play(audio::SoundEvent::UiClick);
            }
        }

        {
            let mut keys = keyboard.borrow_mut();
            keys.set_window_active(
                window.is_active() && size.0 != 0 && size.1 != 0,
                interrupted,
                held_keys,
            );
            keys.set_menu_open(false);
            keys.set_round_frozen(!player.is_takeover() || player.battle().phase().frozen());
            keys.clear_sandbox();
        }

        if player.is_takeover() {
            accumulated = accumulated.saturating_add(dt).min(MAX_ACCUMULATED);
            while accumulated >= TICK_DURATION {
                let pair = keyboard.borrow_mut().next_tick_for(2);
                let human = merge_p1_online_input(pair[0], pair[1]);
                let before = snapshots.current().clone();
                let step = player.step_takeover(human)?;
                if step.advanced {
                    let prev_round = snapshots.current().round_number();
                    snapshots.advance(player.battle());
                    if snapshots.current().round_number() != prev_round {
                        overlay.clear_trails();
                    }
                    overlay.record_trails(snapshots.current());
                    if !step.hits.is_empty() {
                        overlay.record_hits(&before, snapshots.current(), &step.hits);
                    }
                    if audio.status() != audio::QueueStatus::Disabled && !audio.is_muted() {
                        audio::observe_battle_audio(
                            &mut audio,
                            &before,
                            snapshots.current(),
                            &step.inputs,
                        );
                    }
                }
                accumulated -= TICK_DURATION;
            }
        } else if !player.is_paused() {
            let scaled_dt = dt.mul_f64(player.speed());
            let max_replay_accum = TICK_DURATION.saturating_mul(6);
            accumulated = accumulated.saturating_add(scaled_dt).min(max_replay_accum);
            while accumulated >= TICK_DURATION && !player.is_paused() {
                let before = snapshots.current().clone();
                let step = player.step_forward()?;
                if step.advanced {
                    snapshots.advance(player.battle());
                    overlay.record_trails(snapshots.current());
                    if !step.hits.is_empty() {
                        overlay.record_hits(&before, snapshots.current(), &step.hits);
                    }
                    if audio.status() != audio::QueueStatus::Disabled && !audio.is_muted() {
                        audio::observe_battle_audio(
                            &mut audio,
                            &before,
                            snapshots.current(),
                            &step.inputs,
                        );
                    }
                }
                accumulated -= TICK_DURATION;
            }
        } else {
            accumulated = Duration::ZERO;
        }

        overlay.replay_bar = Some(ReplayBarState {
            current_tick: player.current_tick(),
            total_ticks: player.total_ticks(),
            speed_label: player.speed_label(),
            paused: player.is_paused(),
            kill_ticks: player.kill_ticks().to_vec(),
            takeover_slot: player.takeover_slot(),
            takeover_name: player.takeover_slot().map(|s| overlay.tank_name(s)),
            takeover_origin_tick: player.takeover_origin_tick(),
        });

        let title = replay_window_title(&player, pacing, audio.is_muted());
        if title != last_title {
            window.set_title(&title);
            last_title = title;
        }

        if size.0 == 0 || size.1 == 0 {
            let (w, h) = frame.size();
            if w == 0 {
                window.update_with_buffer(&[0xFFFFFF], 1, 1)?;
            } else {
                window.update_with_buffer(frame.pixels(), w, h)?;
            }
            continue;
        }
        let alpha = if !player.is_takeover() && player.is_paused() {
            1.0
        } else {
            pacing.alpha(accumulated)
        };
        frame.render_with_spectator(
            snapshots.frame(alpha),
            show_probes,
            None,
            None,
            Some(&overlay),
            size,
        )?;
        window.update_with_buffer(frame.pixels(), size.0, size.1)?;
    }

    Ok(())
}

fn save_recorded_replay(
    path: &std::path::Path,
    seed: u64,
    tank_count: usize,
    settings: BattleSettings,
    crate_settings: CrateSettings,
    names: &[String],
    total_ticks: u32,
    inputs: &[u8],
) {
    if total_ticks == 0 {
        return;
    }
    let replay = TtrepReplay {
        seed,
        tank_count: tank_count as u8,
        fixed_maze: None,
        max_bullets: settings.max_bullets.min(10) as u8,
        use_smooth_collision: settings.use_smooth_collision,
        crate_max: crate_settings.max_crates().min(10) as u8,
        crate_interval_mult: crate_settings.spawn_interval_multiplier(),
        names: names.to_vec(),
        total_ticks,
        inputs: inputs.to_vec(),
    };
    if let Err(err) = replay.save_to_file(path) {
        eprintln!("[cricket] 保存录像 `{}` 失败: {err}", path.display());
    }
}

fn prepare_cricket_launch(mut launch: LaunchConfig) -> LaunchConfig {
    if let Some(ref teams) = launch.custom_teams {
        while launch.bots.len() < teams.len() {
            launch.bots.push(DesktopBotSpec::Arena(BotSpec::Laika));
        }
    } else if launch.team_2v2 && launch.bots.len() < 4 {
        while launch.bots.len() < 4 {
            launch.bots.push(DesktopBotSpec::Arena(BotSpec::Laika));
        }
    }
    launch
}

fn cricket_round_policy(
    launch: &LaunchConfig,
    tank_count: usize,
) -> (Option<MazeOptions>, bool, bool) {
    let has_custom = launch.custom_teams.is_some();
    let team_2v2 = launch.team_2v2 && !has_custom && tank_count == 4;
    let auto_large = launch.brawl || team_2v2 || has_custom || tank_count >= 4;
    let fixed_maze = launch.fixed_maze.or_else(|| {
        if tank_count >= 13 {
            Some(mega_maze_14x9())
        } else if tank_count >= 9 {
            Some(big_maze_12x8())
        } else if auto_large {
            Some(brawl_large_maze())
        } else {
            None
        }
    });
    let spread_spawns = launch.spread_spawns || auto_large;
    (fixed_maze, spread_spawns, team_2v2)
}

fn run_cricket(launch: LaunchConfig, default_seed: u64) -> Result<(), Box<dyn Error>> {
    let tank_count = launch.bots.len();
    if !(2..=MAX_TANKS).contains(&tank_count) {
        return Err(format!(
            "赛博斗蛐蛐模式需要 2 到 {MAX_TANKS} 个 --bot 槽位，当前收到 {tank_count} 个"
        )
        .into());
    }

    let names = launch.cricket_names();
    let settings = BattleSettings::default();
    let crate_settings = CrateSettings::new(
        if launch.brawl { 5 } else { 4 },
        if launch.brawl { 0.45 } else { 0.75 },
    );
    let options = settings.with_crates(crate_settings);
    let mut round_seed = launch.seed.unwrap_or(default_seed);
    let (mut active_fixed_maze, mut spread_spawns, team_2v2) =
        cricket_round_policy(&launch, tank_count);
    let mut battle = Battle::new_configured_round(
        tank_count,
        options,
        active_fixed_maze,
        round_seed,
        spread_spawns,
        team_2v2,
    )?;
    if let Some(ref teams) = launch.custom_teams {
        if teams.len() == tank_count {
            let _ = battle.set_custom_teams(teams);
        }
    }
    let mut rules = RoundRules::new(round_seed.rotate_left(1));
    rules.randomized = launch.brawl;
    rules.start_round(&mut battle);

    let timeout = Duration::from_millis(launch.bot_timeout_ms.max(1));
    let mut bot_pool = AsyncBotPool::from_specs(&launch.bots, timeout)?;
    let mut laika_bots: Vec<Option<LaikaBot>> = launch
        .bots
        .iter()
        .enumerate()
        .map(|(slot, spec)| {
            matches!(spec, DesktopBotSpec::Arena(BotSpec::Laika))
                .then(|| LaikaBot::new(slot, settings).with_round_start_seed(round_seed))
        })
        .collect();
    let has_laika = laika_bots.iter().any(Option::is_some);
    let human_slots: Vec<usize> = launch
        .bots
        .iter()
        .enumerate()
        .filter_map(|(slot, spec)| matches!(spec, DesktopBotSpec::Human).then_some(slot))
        .collect();

    let mut snapshots = Snapshots::new(&battle);
    // Prime subprocess bots with tick 0 immediately so tick 1 is ready without blocking.
    for slot in 0..tank_count {
        if bot_pool.has_slot(slot) {
            bot_pool.submit_from_battle(
                slot,
                slot,
                &battle,
                snapshots.current(),
                None,
                settings.max_bullets,
            );
        }
    }

    let mut pacing = launch.pacing;
    let mut audio = audio::AudioEngine::new(std::path::Path::new("."));
    let (width, height) = initial_window_size();
    let mut paused = false;
    let recording = launch.record_replay_path.is_some();
    let initial_title = cricket_window_title(
        tank_count,
        team_2v2,
        paused,
        recording,
        rules.randomized,
        pacing,
        audio.is_muted(),
    );
    let mut window = Window::new(
        &initial_title,
        width,
        height,
        WindowOptions {
            resize: true,
            ..WindowOptions::default()
        },
    )?;
    #[cfg(target_os = "windows")]
    window_focus::install(&window)?;
    window.set_background_color(255, 255, 255);
    window.set_target_fps(pacing.fps());

    let mut frame = Frame::new()?;
    let keyboard = Rc::new(RefCell::new(Keyboard::default()));
    window.set_input_callback(Box::new(KeyEvents(Rc::clone(&keyboard))));
    let mut overlay = SpectatorOverlay::new(names.clone(), true);
    let mut show_probes = false;
    let mut last_title = initial_title;
    let mut last = Instant::now();
    let mut accumulated = Duration::ZERO;
    let mut hits_scratch: Vec<Hit> = Vec::new();

    let mut recorded_inputs: Vec<u8> = Vec::new();
    let mut recorded_ticks: u32 = 0;

    while window.is_open() {
        let now = Instant::now();
        let dt = now - last;
        last = now;
        overlay.advance_time(dt.as_secs_f32());
        let size = window.get_size();
        #[cfg(target_os = "windows")]
        let interrupted = window_focus::take_interruption();
        #[cfg(not(target_os = "windows"))]
        let interrupted = false;

        if window.is_key_pressed(Key::Escape, KeyRepeat::No) {
            break;
        }
        if window.is_key_pressed(Key::P, KeyRepeat::No)
            || window.is_key_pressed(Key::Tab, KeyRepeat::No)
        {
            show_probes = !show_probes;
        }
        if window.is_key_pressed(Key::V, KeyRepeat::No) {
            frame.toggle_skin();
        }
        if window.is_key_pressed(Key::F, KeyRepeat::No)
            || window.is_key_pressed(Key::F4, KeyRepeat::No)
        {
            pacing.toggle();
            window.set_target_fps(pacing.fps());
        }
        if window.is_key_pressed(Key::U, KeyRepeat::No) {
            audio.set_muted(!audio.is_muted());
        }
        if window.is_key_pressed(Key::B, KeyRepeat::No) {
            rules.randomized = !rules.randomized;
            battle.set_brawl_shield(rules.randomized);
            audio.play(audio::SoundEvent::UiClick);
            if rules.randomized {
                if active_fixed_maze.is_none() {
                    active_fixed_maze = Some(brawl_large_maze());
                }
                spread_spawns = true;
                battle.set_fixed_maze(active_fixed_maze);
                battle.set_spread_spawns(true);
                rules.activate_mid_round(&mut battle);
                for bot in laika_bots.iter_mut().flatten() {
                    bot.reset_loadout();
                }
                snapshots.refresh_sandbox(&battle);
            }
        }
        if window.is_key_pressed(Key::C, KeyRepeat::No)
            && !battle.phase().frozen()
            && battle.debug_spawn_crate()
        {
            snapshots.refresh_sandbox(&battle);
            audio.play(audio::SoundEvent::UiClick);
        }
        if human_slots.len() < 3 && window.is_key_pressed(Key::L, KeyRepeat::No) {
            overlay.label_mode.cycle();
        }
        if window.is_key_pressed(Key::X, KeyRepeat::No) {
            overlay.show_trails = !overlay.show_trails;
        }
        if human_slots.is_empty() && window.is_key_pressed(Key::Space, KeyRepeat::No) {
            paused = !paused;
            accumulated = Duration::ZERO;
        }
        if window.is_key_pressed(Key::R, KeyRepeat::No) {
            if let Some(ref rec_path) = launch.record_replay_path {
                save_recorded_replay(
                    rec_path,
                    round_seed,
                    tank_count,
                    settings,
                    crate_settings,
                    &names,
                    recorded_ticks,
                    &recorded_inputs,
                );
            }
            round_seed = round_seed.wrapping_add(1);
            battle = Battle::new_configured_round(
                tank_count,
                options,
                active_fixed_maze,
                round_seed,
                spread_spawns,
                team_2v2,
            )?;
            if let Some(ref teams) = launch.custom_teams {
                if teams.len() == tank_count {
                    let _ = battle.set_custom_teams(teams);
                }
            }
            rules.start_round(&mut battle);
            for (slot, bot_opt) in laika_bots.iter_mut().enumerate() {
                if bot_opt.is_some() {
                    *bot_opt = Some(LaikaBot::new(slot, settings).with_round_start_seed(round_seed));
                }
            }
            snapshots = Snapshots::new(&battle);
            audio.reset();
            overlay.clear_trails();
            overlay.clear_thoughts();
            recorded_inputs.clear();
            recorded_ticks = 0;
            accumulated = Duration::ZERO;
            keyboard.borrow_mut().reset();
            for slot in 0..tank_count {
                if bot_pool.has_slot(slot) {
                    bot_pool.submit_from_battle(
                        slot,
                        slot,
                        &battle,
                        snapshots.current(),
                        None,
                        settings.max_bullets,
                    );
                }
            }
        }

        {
            let mut keys = keyboard.borrow_mut();
            keys.set_window_active(
                window.is_active() && size.0 != 0 && size.1 != 0,
                interrupted,
                held_keys,
            );
            keys.set_menu_open(false);
            keys.set_round_frozen(paused || battle.phase().frozen());
            keys.clear_sandbox();
        }

        if !paused {
            accumulated = accumulated.saturating_add(dt).min(MAX_ACCUMULATED);
            while accumulated >= TICK_DURATION {
                let mut inputs = vec![TankInput::default(); tank_count];
                let human_inputs = keyboard.borrow_mut().next_tick_for(3);
                if !battle.phase().frozen() {
                    let full_snap = snapshots.current();
                    let visible_snap = has_laika.then(|| full_snap.visible_for(None));
                    let threats = visible_snap
                        .as_ref()
                        .map(|vis| WorldThreats::from_snapshot(battle.maze(), vis));

                    for (slot, spec) in launch.bots.iter().enumerate() {
                        match spec {
                            DesktopBotSpec::Human => {
                                let h_idx = human_slots
                                    .iter()
                                    .position(|&s| s == slot)
                                    .unwrap_or(0);
                                inputs[slot] = if human_slots.len() == 1 {
                                    merge_p1_online_input(human_inputs[0], human_inputs[1])
                                } else {
                                    human_inputs.get(h_idx).copied().unwrap_or_default()
                                };
                            }
                            DesktopBotSpec::Arena(BotSpec::Laika) => {
                                if let (Some(bot), Some(vis), Some(th)) = (
                                    laika_bots[slot].as_mut(),
                                    visible_snap.as_ref(),
                                    threats.as_ref(),
                                ) {
                                    inputs[slot] =
                                        bot.decide_snapshot_with_threats(battle.maze(), vis, th);
                                    overlay.set_thought(
                                        slot,
                                        Some(laika_status_label(bot.status()).to_string()),
                                    );
                                }
                            }
                            DesktopBotSpec::Arena(BotSpec::Dummy) => {
                                inputs[slot] = TankInput::default();
                            }
                            DesktopBotSpec::Arena(
                                BotSpec::Command(_)
                                | BotSpec::Master
                                | BotSpec::Sniper
                                | BotSpec::Rusher
                                | BotSpec::Trapper,
                            ) => {
                                // Strictly non-blocking 0ms poll so 60/90/120Hz never stalls!
                                let (inp, thought) = bot_pool.poll_action(slot);
                                inputs[slot] = inp;
                                overlay.set_thought(slot, thought);
                            }
                        }
                    }
                }

                if recording {
                    for &inp in &inputs {
                        recorded_inputs.push(encode_input(inp));
                    }
                    recorded_ticks = recorded_ticks.saturating_add(1);
                }

                let before = snapshots.current().clone();
                battle.step_into(&inputs, &mut hits_scratch)?;

                if battle.round_number() != snapshots.current().round_number() {
                    if let Some(ref rec_path) = launch.record_replay_path {
                        save_recorded_replay(
                            rec_path,
                            round_seed,
                            tank_count,
                            settings,
                            crate_settings,
                            &names,
                            recorded_ticks,
                            &recorded_inputs,
                        );
                    }
                    recorded_inputs.clear();
                    recorded_ticks = 0;
                    overlay.clear_trails();
                    rules.start_round(&mut battle);
                    for (slot, bot_opt) in laika_bots.iter_mut().enumerate() {
                        if bot_opt.is_some() {
                            *bot_opt = Some(
                                LaikaBot::new(slot, settings).with_round_start_seed(
                                    round_seed.wrapping_add(battle.round_number()),
                                ),
                            );
                        }
                    }
                    keyboard.borrow_mut().reset();
                } else {
                    rules.spawn_crate_if_due(&mut battle);
                }

                snapshots.advance(&battle);
                overlay.record_trails(snapshots.current());
                if !hits_scratch.is_empty() {
                    overlay.record_hits(&before, snapshots.current(), &hits_scratch);
                }
                if audio.status() != audio::QueueStatus::Disabled && !audio.is_muted() {
                    audio::observe_battle_audio(&mut audio, &before, snapshots.current(), &inputs);
                }

                // Dispatch next tick's observation asynchronously to external bots.
                for slot in 0..tank_count {
                    if bot_pool.has_slot(slot) {
                        bot_pool.submit_from_battle(
                            slot,
                            slot,
                            &battle,
                            snapshots.current(),
                            None,
                            settings.max_bullets,
                        );
                    }
                }

                accumulated -= TICK_DURATION;
            }
        }

        let title = cricket_window_title(
            tank_count,
            team_2v2,
            paused,
            recording,
            rules.randomized,
            pacing,
            audio.is_muted(),
        );
        if title != last_title {
            window.set_title(&title);
            last_title = title;
        }

        if size.0 == 0 || size.1 == 0 {
            let (w, h) = frame.size();
            if w == 0 {
                window.update_with_buffer(&[0xFFFFFF], 1, 1)?;
            } else {
                window.update_with_buffer(frame.pixels(), w, h)?;
            }
            continue;
        }
        let alpha = if paused { 1.0 } else { pacing.alpha(accumulated) };
        frame.render_with_spectator(
            snapshots.frame(alpha),
            show_probes,
            None,
            None,
            Some(&overlay),
            size,
        )?;
        window.update_with_buffer(frame.pixels(), size.0, size.1)?;
    }

    let scores: Vec<u64> = snapshots.current().tanks().iter().map(|t| t.score).collect();
    bot_pool.send_end_all(&scores);
    bot_pool.shutdown_all();
    if let Some(ref rec_path) = launch.record_replay_path {
        save_recorded_replay(
            rec_path,
            round_seed,
            tank_count,
            settings,
            crate_settings,
            &names,
            recorded_ticks,
            &recorded_inputs,
        );
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let default_seed = time.as_secs() ^ u64::from(time.subsec_nanos()).rotate_left(32);
    let launch = parse_launch_config(std::env::args());
    if let Some(err) = launch.bot_errors.first() {
        return Err(err.clone().into());
    }
    if launch.bench_render {
        return run_render_bench(launch.pacing, launch.seed.unwrap_or(0x4399));
    }
    if let Some(replay_path) = launch.replay_path.clone() {
        return run_replay(replay_path, launch.pacing);
    }
    if let Some(net_cfg) = launch.net_config() {
        let bridge_bot = (!launch.spectate)
            .then(|| launch.bots.first().cloned())
            .flatten();
        let bot_timeout = Duration::from_millis(launch.bot_timeout_ms.max(1));
        if let Some(ticks) = launch.headless_net_ticks {
            return run_headless_net(net_cfg, ticks, bridge_bot, bot_timeout);
        }
        return run_windowed_net(
            net_cfg,
            launch.pacing,
            launch.seed.unwrap_or(default_seed),
            bridge_bot,
            bot_timeout,
        );
    }
    if !launch.bots.is_empty() || launch.team_2v2 || launch.custom_teams.is_some() {
        return run_cricket(prepare_cricket_launch(launch), default_seed);
    }
    let mut match_seed = launch.seed.unwrap_or(default_seed);
    let is_3v3 = launch.is_3v3;
    let mut mode = launch.mode;
    let bot_timeout = Duration::from_millis(launch.bot_timeout_ms.max(1));
    let mut menu = MenuOverlayState::default();
    if launch.brawl {
        menu.enable_brawl_defaults();
    }
    let mut initial_cfg = MatchConfig::from_game_mode(mode);
    if launch.brawl {
        initial_cfg.brawl = true;
    }
    if launch.fixed_maze.is_some() {
        initial_cfg.large_maze = true;
    }
    let mut battle = build_battle_for_match(
        menu.preferences(),
        &initial_cfg,
        launch.fixed_maze,
        match_seed,
    )?;
    if launch.classic_ai_pool {
        battle.set_enabled_specials(&[tank_core::WeaponKind::Laser]);
    }
    let mut roster = InteractiveRoster::from_config(
        initial_cfg,
        menu.preferences().battle_settings(),
        match_seed,
        bot_timeout,
    );
    let mut pacing = launch.pacing;
    let mut rules = RoundRules::new(match_seed.rotate_left(1));
    if is_3v3 || launch.brawl {
        rules.randomized = true;
    }
    rules.start_round(&mut battle);
    let mut audio = audio::AudioEngine::new(std::path::Path::new("."));
    let (width, height) = if is_3v3 {
        large_window_size()
    } else {
        initial_window_size()
    };
    let mut window = Window::new(
        &window_title_text(&roster.config.label, pacing, rules.randomized, audio.is_muted()),
        width,
        height,
        WindowOptions {
            resize: true,
            ..WindowOptions::default()
        },
    )?;
    #[cfg(target_os = "windows")]
    window_focus::install(&window)?;
    window.set_background_color(255, 255, 255);
    window.set_target_fps(pacing.fps());
    let mut frame = Frame::new()?;
    let keyboard = Rc::new(RefCell::new(Keyboard::default()));
    window.set_input_callback(Box::new(KeyEvents(Rc::clone(&keyboard))));
    let mut snapshots = Snapshots::new(&battle);
    roster.prime_subprocesses(&battle, snapshots.current(), menu.preferences().max_bullets() as usize);
    menu.start_custom_match(
        roster.names.clone(),
        roster.colors.clone(),
        roster.config.team_2v2,
        roster.config.custom_teams.clone(),
        snapshots.current(),
    );
    let mut overlay = SpectatorOverlay::new(
        roster.names.clone(),
        roster.has_subprocess_bots() || roster.config.slots.len() > 2,
    );
    let mut active_replay: Option<(ReplayPlayer, String)> = None;
    let mut replay_snapshots: Option<Snapshots> = None;
    let mut hits_scratch: Vec<Hit> = Vec::new();
    let mut show_probes = false;
    let mut last_mouse_down = false;
    let mut last_title = String::new();
    let mut last = Instant::now();
    let mut accumulated = Duration::ZERO;

    // Keep using buffer presentation while minimized so queued events still reach the callback.
    while window.is_open() {
        let now = Instant::now();
        let dt = now - last;
        last = now;
        overlay.advance_time(dt.as_secs_f32());
        let size = window.get_size();
        #[cfg(target_os = "windows")]
        let interrupted = window_focus::take_interruption();
        #[cfg(not(target_os = "windows"))]
        let interrupted = false;

        menu.sync_runtime(RuntimeUiState {
            brawl_active: rules.randomized,
            audio_muted: audio.is_muted(),
            pacing_index: pacing.menu_index(),
            pacing_short: pacing.rail_label(),
            trails_enabled: overlay.show_trails,
            label_mode_short: overlay.label_mode.short_label(),
            in_replay: active_replay.is_some(),
            active_replay_name: active_replay.as_ref().map(|(_, n)| n.clone()),
        });

        let mut pending_events: Vec<MenuEvent> = Vec::new();

        if size.0 > 0 && size.1 > 0 {
            let cursor = window.get_mouse_pos(MouseMode::Clamp);
            menu.set_hover(cursor, size);
            let mouse_down = window.get_mouse_down(MouseButton::Left);
            if mouse_down && !last_mouse_down {
                if let Some((mx, my)) = cursor {
                    let ev = menu.click_window(mx, my, size);
                    if ev != MenuEvent::Ignored {
                        audio.play(audio::SoundEvent::UiClick);
                        pending_events.push(ev);
                    } else if let Some((ref mut player, _)) = active_replay {
                        if !player.is_takeover() && !menu.pauses_battle() {
                            let pt = Frame::stage_point((mx, my), size);
                            if let Some(target_tick) = SpectatorOverlay::replay_bar_hit_test(
                                pt.x as f32,
                                pt.y as f32,
                                player.total_ticks(),
                            ) {
                                if player.seek(target_tick).is_ok() {
                                    replay_snapshots = Some(Snapshots::new(player.battle()));
                                    audio.reset();
                                    overlay.clear_trails();
                                    overlay.clear_kill_feed();
                                    accumulated = Duration::ZERO;
                                }
                            }
                        }
                    }
                }
            }
            last_mouse_down = mouse_down;
        }

        // Non-conflicting quick keys for replay & spectator overlays when menu is closed
        if !menu.pauses_battle() {
            if !roster.has_p3_human() && window.is_key_pressed(Key::L, KeyRepeat::No) {
                overlay.label_mode.cycle();
            }
            if window.is_key_pressed(Key::X, KeyRepeat::No) {
                overlay.show_trails = !overlay.show_trails;
            }
            if let Some((ref mut player, _)) = active_replay {
                if player.is_takeover() {
                    if window.is_key_pressed(Key::Backspace, KeyRepeat::No) {
                        if player.cancel_takeover().is_ok() {
                            replay_snapshots = Some(Snapshots::new(player.battle()));
                            audio.reset();
                            audio.play(audio::SoundEvent::UiClick);
                            keyboard.borrow_mut().reset();
                            overlay.clear_trails();
                            overlay.clear_kill_feed();
                            accumulated = Duration::ZERO;
                        }
                    } else if window.is_key_pressed(Key::C, KeyRepeat::No) {
                        player.cycle_takeover_slot();
                        audio.play(audio::SoundEvent::UiClick);
                    }
                } else {
                    if window.is_key_pressed(Key::Space, KeyRepeat::No) {
                        player.toggle_pause();
                        accumulated = Duration::ZERO;
                    }
                    if window.is_key_pressed(Key::LeftBracket, KeyRepeat::No) {
                        player.speed_down();
                    }
                    if window.is_key_pressed(Key::RightBracket, KeyRepeat::No) {
                        player.speed_up();
                    }
                    for (tier, key) in [
                        (0, Key::Key1),
                        (1, Key::Key2),
                        (2, Key::Key3),
                        (3, Key::Key4),
                        (4, Key::Key5),
                    ] {
                        if window.is_key_pressed(key, KeyRepeat::No) {
                            player.set_speed_tier(tier);
                        }
                    }
                    if window.is_key_pressed(Key::Home, KeyRepeat::No) {
                        if player.seek(0).is_ok() {
                            replay_snapshots = Some(Snapshots::new(player.battle()));
                            audio.reset();
                            overlay.clear_trails();
                            overlay.clear_kill_feed();
                            accumulated = Duration::ZERO;
                        }
                    }
                    if window.is_key_pressed(Key::End, KeyRepeat::No) {
                        let end = player.total_ticks();
                        if player.seek(end).is_ok() {
                            replay_snapshots = Some(Snapshots::new(player.battle()));
                            audio.reset();
                            overlay.clear_trails();
                            overlay.clear_kill_feed();
                            accumulated = Duration::ZERO;
                        }
                    }
                    if window.is_key_pressed(Key::Left, KeyRepeat::No) {
                        let delta = if player.is_paused() { 1 } else { 10 };
                        if player.step_backward(delta).is_ok() {
                            replay_snapshots = Some(Snapshots::new(player.battle()));
                            audio.reset();
                            overlay.clear_trails();
                            overlay.clear_kill_feed();
                            accumulated = Duration::ZERO;
                        }
                    }
                    if window.is_key_pressed(Key::Right, KeyRepeat::No) {
                        if let Some(ref mut rsnaps) = replay_snapshots {
                            let before = rsnaps.current().clone();
                            if let Ok(step) = player.step_forward() {
                                if step.advanced {
                                    rsnaps.advance(player.battle());
                                    overlay.record_trails(rsnaps.current());
                                    if !step.hits.is_empty() {
                                        overlay.record_hits(&before, rsnaps.current(), &step.hits);
                                    }
                                    if audio.status() != audio::QueueStatus::Disabled
                                        && !audio.is_muted()
                                    {
                                        audio::observe_battle_audio(
                                            &mut audio,
                                            &before,
                                            rsnaps.current(),
                                            &step.inputs,
                                        );
                                    }
                                }
                            }
                        }
                        accumulated = Duration::ZERO;
                    }
                    if window.is_key_pressed(Key::G, KeyRepeat::No) {
                        if player.start_takeover(None).is_ok() {
                            keyboard.borrow_mut().reset();
                            accumulated = Duration::ZERO;
                            audio.play(audio::SoundEvent::UiClick);
                        }
                    }
                }
            }
        }

        {
            let mut keys = keyboard.borrow_mut();
            keys.set_window_active(
                window.is_active() && size.0 != 0 && size.1 != 0,
                interrupted,
                held_keys,
            );
            keys.set_p2_human_active(active_replay.is_none() && roster.has_p2_human());
            keys.set_menu_open(menu.pauses_battle());
            let frozen_now = if let Some((ref player, _)) = active_replay {
                !player.is_takeover() || player.battle().phase().frozen() || menu.pauses_battle()
            } else {
                battle.phase().frozen() || menu.pauses_battle()
            };
            keys.set_round_frozen(frozen_now);

            if keys.take_press(Key::Escape) {
                let ev = menu.key(MenuKey::Escape);
                if ev != MenuEvent::Ignored {
                    audio.play(audio::SoundEvent::UiClick);
                    pending_events.push(ev);
                }
            }
            if !roster.has_p2_human() && keys.take_press(Key::M) {
                let ev = menu.key(MenuKey::ToggleModes);
                if ev != MenuEvent::Ignored {
                    audio.play(audio::SoundEvent::UiClick);
                    pending_events.push(ev);
                }
            }
            if active_replay.is_none() && keys.take_press(Key::G) {
                let ev = menu.key(MenuKey::ToggleModes);
                if ev != MenuEvent::Ignored {
                    audio.play(audio::SoundEvent::UiClick);
                    pending_events.push(ev);
                }
            }
            if keys.take_press(Key::T) {
                let ev = menu.key(MenuKey::ToggleSettings);
                if ev != MenuEvent::Ignored {
                    audio.play(audio::SoundEvent::UiClick);
                    pending_events.push(ev);
                }
            }
            if menu.pauses_battle() {
                if keys.take_press(Key::Enter) {
                    let ev = menu.key(MenuKey::Enter);
                    if ev != MenuEvent::Ignored {
                        audio.play(audio::SoundEvent::UiClick);
                        pending_events.push(ev);
                    }
                }
                for (num, key) in [
                    (1, Key::Key1),
                    (2, Key::Key2),
                    (3, Key::Key3),
                    (4, Key::Key4),
                ] {
                    if keys.take_press(key) {
                        let ev = menu.key(MenuKey::ModeNumber(num));
                        if ev != MenuEvent::Ignored {
                            audio.play(audio::SoundEvent::UiClick);
                            pending_events.push(ev);
                        }
                    }
                }
                keys.clear_sandbox();
            }
            if keys.take_press(Key::P) | keys.take_press(Key::Tab) {
                show_probes = !show_probes;
            }
            if keys.take_toggle(Key::V) {
                frame.toggle_skin();
            }
            if keys.take_press(Key::N) && active_replay.is_none() {
                mode = next_game_mode(mode);
                pending_events.push(MenuEvent::StartMatch(MatchConfig::from_game_mode(mode)));
            }
            if keys.take_toggle(Key::F) | keys.take_toggle(Key::F4) {
                pacing.toggle();
                window.set_target_fps(pacing.fps());
            }
            if keys.take_toggle(Key::B) && active_replay.is_none() {
                pending_events.push(MenuEvent::ToggleBrawl);
            }
            if keys.take_toggle(Key::U) {
                pending_events.push(MenuEvent::ToggleAudio);
            }
            if !menu.pauses_battle() && active_replay.is_none() && keys.take_press(Key::R) {
                pending_events.push(MenuEvent::RestartRound);
            }
            if !menu.pauses_battle() && active_replay.is_none() {
                let sandbox_changed = if roster.all_ai() {
                    let (loadout, crate_spawned) = keys.apply_duel_sandbox(&mut battle);
                    if loadout {
                        roster.reset_laika_loadouts();
                    }
                    loadout || crate_spawned
                } else {
                    keys.apply_sandbox(&mut battle)
                };
                if sandbox_changed {
                    snapshots.refresh_sandbox(&battle);
                }
            } else {
                keys.clear_sandbox();
            }
        }

        // Dispatch all Menu & Right-Rail events cleanly
        for event in pending_events {
            match event {
                MenuEvent::Ignored | MenuEvent::Consumed => {}
                MenuEvent::ApplySettings(_) => {
                    menu.preferences().apply_weapon_pool(&mut battle);
                }
                MenuEvent::ToggleAudio => {
                    audio.set_muted(!audio.is_muted());
                }
                MenuEvent::CyclePacing => {
                    pacing.cycle_menu();
                    window.set_target_fps(pacing.fps());
                }
                MenuEvent::SetPacingIndex(idx) => {
                    pacing = RenderPacing::from_menu_index(idx);
                    window.set_target_fps(pacing.fps());
                }
                MenuEvent::ToggleTrails => {
                    overlay.show_trails = !overlay.show_trails;
                }
                MenuEvent::CycleHudLabels => {
                    overlay.label_mode.cycle();
                }
                MenuEvent::ToggleBrawl => {
                    if active_replay.is_none() {
                        rules.randomized = !rules.randomized;
                        battle.set_brawl_shield(rules.randomized);
                        if rules.randomized {
                            rules.activate_mid_round(&mut battle);
                            roster.reset_laika_loadouts();
                            snapshots.refresh_sandbox(&battle);
                        }
                    }
                }
                MenuEvent::SpawnCrate => {
                    if active_replay.is_none() && battle.debug_spawn_crate() {
                        snapshots.refresh_sandbox(&battle);
                    }
                }
                MenuEvent::GrantWeapon(weapon) => {
                    if active_replay.is_none() {
                        if battle.debug_set_weapon(0, weapon) {
                            roster.reset_laika_loadouts();
                            snapshots.refresh_sandbox(&battle);
                        }
                    }
                }
                MenuEvent::GrantEquipment(equip) => {
                    if active_replay.is_none() {
                        let cur = battle.tanks().first().and_then(|t| t.equipment());
                        let next = if cur == Some(equip) { None } else { Some(equip) };
                        if next == Some(EquipmentKind::ElToro)
                            && battle
                                .tanks()
                                .first()
                                .is_some_and(|t| t.weapon() != WeaponKind::Bullet)
                        {
                            battle.debug_set_weapon(0, WeaponKind::Bullet);
                        }
                        if battle.set_equipment(0, next) {
                            roster.reset_laika_loadouts();
                            snapshots.refresh_sandbox(&battle);
                        }
                    }
                }
                MenuEvent::RestartRound => {
                    if let Some((ref mut player, _)) = active_replay {
                        if player.seek(0).is_ok() {
                            replay_snapshots = Some(Snapshots::new(player.battle()));
                            audio.reset();
                            overlay.clear_trails();
                            overlay.clear_kill_feed();
                            accumulated = Duration::ZERO;
                        }
                    } else {
                        battle.restart_round()?;
                        if let Some(ref teams) = roster.config.custom_teams {
                            if teams.len() == battle.tanks().len() {
                                let _ = battle.set_custom_teams(teams);
                            }
                        }
                        menu.preferences()
                            .configure_new_round(&mut battle, match_seed);
                        rules.start_round(&mut battle);
                        roster.reset_laika_for_round(
                            menu.preferences().battle_settings(),
                            match_seed,
                        );
                        snapshots.advance(&battle);
                        roster.prime_subprocesses(
                            &battle,
                            snapshots.current(),
                            menu.preferences().max_bullets() as usize,
                        );
                        menu.observe_snapshot(snapshots.current());
                        overlay.clear_trails();
                        overlay.clear_kill_feed();
                        overlay.clear_thoughts();
                        audio.reset();
                        accumulated = Duration::ZERO;
                        keyboard.borrow_mut().reset();
                    }
                }
                MenuEvent::StartMatch(cfg) => {
                    // Exit replay if active
                    active_replay = None;
                    replay_snapshots = None;
                    overlay.replay_bar = None;

                    let old_scores: Vec<u64> =
                        snapshots.current().tanks().iter().map(|t| t.score).collect();
                    roster.shutdown(&old_scores);

                    match_seed = match_seed.wrapping_add(1);
                    rules.randomized = cfg.brawl;
                    battle = build_battle_for_match(menu.preferences(), &cfg, None, match_seed)?;
                    rules.start_round(&mut battle);
                    roster = InteractiveRoster::from_config(
                        cfg,
                        menu.preferences().battle_settings(),
                        match_seed,
                        bot_timeout,
                    );
                    snapshots = Snapshots::new(&battle);
                    roster.prime_subprocesses(
                        &battle,
                        snapshots.current(),
                        menu.preferences().max_bullets() as usize,
                    );
                    menu.start_custom_match(
                        roster.names.clone(),
                        roster.colors.clone(),
                        roster.config.team_2v2,
                        roster.config.custom_teams.clone(),
                        snapshots.current(),
                    );
                    overlay.set_names(roster.names.clone());
                    overlay.clear_trails();
                    overlay.clear_kill_feed();
                    overlay.clear_thoughts();
                    if roster.has_subprocess_bots() || roster.config.slots.len() > 2 {
                        overlay.label_mode = LabelMode::FloatingTranslucent;
                    }
                    audio.reset();
                    audio.play(audio::SoundEvent::UiClick);
                    accumulated = Duration::ZERO;
                    keyboard.borrow_mut().reset();
                }
                MenuEvent::StartReplay(path) => match ReplayPlayer::load_file(&path) {
                    Ok(player) => {
                        let fname = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("replay.ttrep")
                            .to_string();
                        let r_snaps = Snapshots::new(player.battle());
                        overlay.set_names(player.names());
                        overlay.label_mode = LabelMode::FloatingTranslucent;
                        overlay.clear_trails();
                        overlay.clear_kill_feed();
                        overlay.clear_thoughts();
                        active_replay = Some((player, fname));
                        replay_snapshots = Some(r_snaps);
                        audio.reset();
                        accumulated = Duration::ZERO;
                        keyboard.borrow_mut().reset();
                    }
                    Err(err) => {
                        eprintln!("[menu] 加载录像失败: {err}");
                        menu.set_sandbox_feedback("录像加载失败");
                    }
                },
                MenuEvent::ExitReplay => {
                    active_replay = None;
                    replay_snapshots = None;
                    overlay.replay_bar = None;
                    overlay.set_names(roster.names.clone());
                    overlay.clear_trails();
                    overlay.clear_kill_feed();
                    audio.reset();
                    accumulated = Duration::ZERO;
                    keyboard.borrow_mut().reset();
                }
            }
        }

        // Advance Simulation (either active Replay Workshop or live Interactive Battle)
        if menu.pauses_battle() {
            accumulated = Duration::ZERO;
        } else if let (Some((ref mut player, _)), Some(ref mut rsnaps)) =
            (active_replay.as_mut(), replay_snapshots.as_mut())
        {
            if player.is_takeover() {
                accumulated = accumulated.saturating_add(dt).min(MAX_ACCUMULATED);
                while accumulated >= TICK_DURATION {
                    let pair = keyboard.borrow_mut().next_tick_for(2);
                    let human = merge_p1_online_input(pair[0], pair[1]);
                    let before = rsnaps.current().clone();
                    if let Ok(step) = player.step_takeover(human) {
                        if step.advanced {
                            let prev_round = rsnaps.current().round_number();
                            rsnaps.advance(player.battle());
                            if rsnaps.current().round_number() != prev_round {
                                overlay.clear_trails();
                            }
                            overlay.record_trails(rsnaps.current());
                            if !step.hits.is_empty() {
                                overlay.record_hits(&before, rsnaps.current(), &step.hits);
                            }
                            if audio.status() != audio::QueueStatus::Disabled && !audio.is_muted() {
                                audio::observe_battle_audio(
                                    &mut audio,
                                    &before,
                                    rsnaps.current(),
                                    &step.inputs,
                                );
                            }
                        }
                    }
                    accumulated -= TICK_DURATION;
                }
            } else if !player.is_paused() {
                let scaled_dt = dt.mul_f64(player.speed());
                let max_replay_accum = TICK_DURATION.saturating_mul(6);
                accumulated = accumulated.saturating_add(scaled_dt).min(max_replay_accum);
                while accumulated >= TICK_DURATION && !player.is_paused() {
                    let before = rsnaps.current().clone();
                    if let Ok(step) = player.step_forward() {
                        if step.advanced {
                            rsnaps.advance(player.battle());
                            overlay.record_trails(rsnaps.current());
                            if !step.hits.is_empty() {
                                overlay.record_hits(&before, rsnaps.current(), &step.hits);
                            }
                            if audio.status() != audio::QueueStatus::Disabled && !audio.is_muted() {
                                audio::observe_battle_audio(
                                    &mut audio,
                                    &before,
                                    rsnaps.current(),
                                    &step.inputs,
                                );
                            }
                        }
                    }
                    accumulated -= TICK_DURATION;
                }
            } else {
                accumulated = Duration::ZERO;
            }
            overlay.replay_bar = Some(ReplayBarState {
                current_tick: player.current_tick(),
                total_ticks: player.total_ticks(),
                speed_label: player.speed_label(),
                paused: player.is_paused(),
                kill_ticks: player.kill_ticks().to_vec(),
                takeover_slot: player.takeover_slot(),
                takeover_name: player.takeover_slot().map(|s| overlay.tank_name(s)),
                takeover_origin_tick: player.takeover_origin_tick(),
            });
        } else {
            accumulated = accumulated.saturating_add(dt).min(MAX_ACCUMULATED);
            while accumulated >= TICK_DURATION {
                let tank_count = battle.tanks().len();
                let key_inputs = keyboard.borrow_mut().next_tick_for(3);
                let mut inputs = vec![TankInput::default(); tank_count];
                if !battle.phase().frozen() {
                    let cur_snap = snapshots.current();
                    let visible = cur_snap.visible_for(None);
                    let threats = roster
                        .laika_bots
                        .iter()
                        .any(Option::is_some)
                        .then(|| WorldThreats::from_snapshot(battle.maze(), &visible));
                    for slot in 0..tank_count {
                        match roster.config.slots.get(slot).copied() {
                            Some(SlotController::Human(p)) => {
                                if !roster.has_p2_human() && p == 0 {
                                    inputs[slot] = merge_p1_online_input(key_inputs[0], key_inputs[1]);
                                } else if let Some(&inp) = key_inputs.get(p) {
                                    inputs[slot] = inp;
                                }
                            }
                            Some(SlotController::Bot(_)) => {
                                if roster.bot_pool.has_slot(slot) {
                                    let (inp, thought) = roster.bot_pool.poll_action(slot);
                                    inputs[slot] = inp;
                                    overlay.set_thought(slot, thought);
                                } else if let Some(bot) =
                                    roster.laika_bots.get_mut(slot).and_then(Option::as_mut)
                                {
                                    inputs[slot] = if let Some(ref th) = threats {
                                        bot.decide_snapshot_with_threats(battle.maze(), &visible, th)
                                    } else {
                                        bot.input(battle.maze(), &visible)
                                    };
                                    overlay.set_thought(
                                        slot,
                                        Some(laika_status_label(bot.status()).to_string()),
                                    );
                                }
                            }
                            None => {}
                        }
                    }
                }
                let before = snapshots.current().clone();
                hits_scratch.clear();
                battle.step_into(&inputs, &mut hits_scratch)?;
                let mut keys = keyboard.borrow_mut();
                keys.set_round_frozen(battle.phase().frozen());
                if battle.round_number() != snapshots.current().round_number() {
                    match_seed = match_seed.wrapping_add(1);
                    menu.preferences()
                        .configure_new_round(&mut battle, match_seed);
                    rules.start_round(&mut battle);
                    roster.reset_laika_for_round(menu.preferences().battle_settings(), match_seed);
                    overlay.clear_trails();
                    keys.reset();
                } else {
                    rules.spawn_crate_if_due(&mut battle);
                }
                drop(keys);
                snapshots.advance(&battle);
                menu.observe_snapshot(snapshots.current());
                overlay.record_trails(snapshots.current());
                if !hits_scratch.is_empty() {
                    overlay.record_hits(&before, snapshots.current(), &hits_scratch);
                }
                if audio.status() != audio::QueueStatus::Disabled && !audio.is_muted() {
                    audio::observe_battle_audio(&mut audio, &before, snapshots.current(), &inputs);
                }
                roster.prime_subprocesses(
                    &battle,
                    snapshots.current(),
                    menu.preferences().max_bullets() as usize,
                );
                accumulated -= TICK_DURATION;
            }
        }

        // Update Window Title cleanly
        let title = if let Some((ref player, _)) = active_replay {
            replay_window_title(player, pacing, audio.is_muted())
        } else {
            window_title_text(
                &roster.config.label,
                pacing,
                rules.randomized || menu.preferences().random_opening,
                audio.is_muted(),
            )
        };
        if title != last_title {
            window.set_title(&title);
            last_title = title;
        }

        if size.0 == 0 || size.1 == 0 {
            let (width, height) = frame.size();
            if width == 0 {
                window.update_with_buffer(&[0xFFFFFF], 1, 1)?;
            } else {
                window.update_with_buffer(frame.pixels(), width, height)?;
            }
            continue;
        }

        if let (Some((ref player, _)), Some(ref rsnaps)) = (&active_replay, &replay_snapshots) {
            let alpha = if !player.is_takeover() && player.is_paused() {
                1.0
            } else {
                pacing.alpha(accumulated)
            };
            frame.render_with_spectator(
                rsnaps.frame(alpha),
                show_probes,
                None,
                Some(&menu),
                Some(&overlay),
                size,
            )?;
        } else {
            let alpha = if menu.pauses_battle() {
                1.0
            } else {
                pacing.alpha(accumulated)
            };
            let show_laika = roster.has_any_ai().then(|| roster.laika_status()).flatten();
            let show_spectator = overlay.show_trails
                || overlay.label_mode != LabelMode::Hidden
                || roster.has_subprocess_bots()
                || roster.config.slots.len() > 2;
            frame.render_with_spectator(
                snapshots.frame(alpha),
                show_probes,
                show_laika,
                Some(&menu),
                show_spectator.then_some(&overlay),
                size,
            )?;
        }
        window.update_with_buffer(frame.pixels(), size.0, size.1)?;
    }

    let final_scores: Vec<u64> = snapshots.current().tanks().iter().map(|t| t.score).collect();
    roster.shutdown(&final_scores);
    Ok(())
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod window_focus {
    use std::{cell::Cell, ffi::c_void, io};

    use minifb::Window;

    type SubclassProc = extern "system" fn(*mut c_void, u32, usize, isize, usize, usize) -> isize;

    #[link(name = "comctl32")]
    extern "system" {
        fn SetWindowSubclass(
            window: *mut c_void,
            proc: SubclassProc,
            id: usize,
            data: usize,
        ) -> i32;
        fn RemoveWindowSubclass(window: *mut c_void, proc: SubclassProc, id: usize) -> i32;
        fn DefSubclassProc(window: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    thread_local! {
        static INTERRUPTED: Cell<bool> = const { Cell::new(true) };
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    fn disable_window_ime(hwnd: *mut c_void) {
        // 动态加载系统自带 imm32.dll，兼容 windows-gnu 工具链且防止按 WASD 时弹出中文输入法候选框。
        unsafe {
            let module = LoadLibraryA(b"imm32.dll\0".as_ptr());
            if module.is_null() {
                return;
            }
            let proc = GetProcAddress(module, b"ImmAssociateContext\0".as_ptr());
            if proc.is_null() {
                return;
            }
            let associate: extern "system" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(proc);
            associate(hwnd, std::ptr::null_mut());
        }
    }

    pub fn install(window: &Window) -> io::Result<()> {
        let hwnd = window.get_window_handle();
        // minifb owns the live HWND on this thread. The callback stores no window pointer.
        let installed = unsafe { SetWindowSubclass(hwnd, observe, 0, 0) };
        if installed == 0 {
            return Err(io::Error::other("无法监听窗口失焦和最小化消息"));
        }
        disable_window_ime(hwnd);
        Ok(())
    }

    pub fn take_interruption() -> bool {
        INTERRUPTED.with(|interrupted| interrupted.replace(false))
    }

    extern "system" fn observe(
        window: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
        id: usize,
        _data: usize,
    ) -> isize {
        const WM_SIZE: u32 = 0x0005;
        const WM_SETFOCUS: u32 = 0x0007;
        const WM_KILLFOCUS: u32 = 0x0008;
        const WM_NCDESTROY: u32 = 0x0082;
        const SIZE_MINIMIZED: usize = 1;

        if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) || (msg == WM_SIZE && wparam == SIZE_MINIMIZED)
        {
            // A loss and regain in one message pump must still clear that input batch.
            INTERRUPTED.with(|interrupted| interrupted.set(true));
        }
        // The live HWND, message and subclass ID come directly from Comctl32.
        unsafe {
            if msg == WM_NCDESTROY {
                RemoveWindowSubclass(window, observe, id);
            }
            DefSubclassProc(window, msg, wparam, lparam)
        }
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn held_keys() -> Option<Vec<Key>> {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }

    const KEYS: &[(Key, u8)] = &[
        (Key::W, b'W'),
        (Key::A, b'A'),
        (Key::S, b'S'),
        (Key::D, b'D'),
        (Key::Q, b'Q'),
        (Key::I, b'I'),
        (Key::J, b'J'),
        (Key::K, b'K'),
        (Key::L, b'L'),
        (Key::M, b'M'),
        (Key::O, b'O'),
        (Key::Space, 0x20),
        (Key::Enter, 0x0D),
        (Key::Left, 0x25),
        (Key::Up, 0x26),
        (Key::Right, 0x27),
        (Key::Down, 0x28),
        (Key::Key0, b'0'),
        (Key::Key1, b'1'),
        (Key::Key2, b'2'),
        (Key::Key3, b'3'),
        (Key::Key4, b'4'),
        (Key::Key5, b'5'),
        (Key::Key6, b'6'),
        (Key::Key7, b'7'),
        (Key::Key8, b'8'),
        (Key::Key9, b'9'),
        (Key::C, b'C'),
        (Key::R, b'R'),
        (Key::Escape, 0x1B),
        (Key::Tab, 0x09),
        (Key::P, b'P'),
        (Key::N, b'N'),
        (Key::V, b'V'),
        (Key::F, b'F'),
        (Key::F4, 0x73),
        (Key::B, b'B'),
        (Key::U, b'U'),
        (Key::G, b'G'),
        (Key::T, b'T'),
    ];

    // The high bit is the current key level, independent of focus or queued messages.
    Some(
        KEYS.iter()
            .filter_map(|&(key, vk)| {
                (unsafe { GetAsyncKeyState(i32::from(vk)) } < 0).then_some(key)
            })
            .collect(),
    )
}

#[cfg(not(target_os = "windows"))]
fn held_keys() -> Option<Vec<Key>> {
    None
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn large_window_size() -> (usize, usize) {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(context: *mut c_void) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
    }

    let (screen_width, screen_height) = unsafe {
        SetProcessDpiAwarenessContext(-4_isize as *mut c_void);
        (GetSystemMetrics(0), GetSystemMetrics(1))
    };
    let scale = (f64::from(screen_width) * 0.96 / WIDTH as f64)
        .min(f64::from(screen_height) * 0.92 / HEIGHT as f64)
        .max(1.0);
    (
        (WIDTH as f64 * scale).round() as usize,
        (HEIGHT as f64 * scale).round() as usize,
    )
}

#[cfg(not(target_os = "windows"))]
fn large_window_size() -> (usize, usize) {
    (WIDTH * 2, HEIGHT * 2)
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn initial_window_size() -> (usize, usize) {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(context: *mut c_void) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
    }

    // Win32 的 -4 是 Per-Monitor V2 预定义句柄，不会被当作内存地址解引用。
    // 必须在 minifb 创建窗口之前设置，以物理像素计算客户区尺寸。
    let (screen_width, screen_height) = unsafe {
        SetProcessDpiAwarenessContext(-4_isize as *mut c_void);
        (GetSystemMetrics(0), GetSystemMetrics(1))
    };
    let scale = 2.0_f64
        .min(f64::from(screen_width) * 0.94 / WIDTH as f64)
        .min(f64::from(screen_height) * 0.90 / HEIGHT as f64);
    let scale = if scale >= 1.0 {
        scale.floor()
    } else if scale > 0.0 {
        scale
    } else {
        1.0
    };
    (
        (WIDTH as f64 * scale).round() as usize,
        (HEIGHT as f64 * scale).round() as usize,
    )
}

#[cfg(not(target_os = "windows"))]
fn initial_window_size() -> (usize, usize) {
    (WIDTH * 2, HEIGHT * 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f2_cycles_through_human_and_bot_slots() {
        let settings = BattleSettings::default();
        let mut mode = Mode::Local;
        for slots in [[false, false], [false, true], [true, true], [false, false]] {
            assert_eq!(mode.bots(settings).map(|bot| bot.is_some()), slots);
            mode = mode.next();
        }
    }

    #[test]
    fn f4_toggles_pacing_and_uses_latest_snapshot_in_native_mode() {
        let mut pacing = RenderPacing::default();
        assert_eq!(pacing, RenderPacing::Smooth60);
        assert_eq!(pacing.fps(), 60);
        assert_eq!(pacing.label(), "60Hz插值");
        assert_eq!(pacing.alpha(TICK_DURATION / 2), 0.5);
        assert_eq!(pacing.alpha(TICK_DURATION * 2), 1.0);

        pacing.toggle();
        assert_eq!(pacing, RenderPacing::Smooth90);
        assert_eq!(pacing.fps(), 90);
        assert_eq!(pacing.label(), "90Hz插值");
        assert_eq!(pacing.alpha(TICK_DURATION / 2), 0.5);
        assert!(window_title(Mode::LaikaDuel, pacing, false, false)
            .contains("[双Laika] [90Hz插值]"));

        pacing.toggle();
        assert_eq!(pacing, RenderPacing::Smooth120);
        assert_eq!(pacing.fps(), 120);
        assert_eq!(pacing.label(), "120Hz插值");
        assert_eq!(pacing.alpha(TICK_DURATION / 2), 0.5);
        assert!(window_title(Mode::LaikaDuel, pacing, false, false)
            .contains("[双Laika] [120Hz插值]"));

        pacing.toggle();
        assert_eq!(pacing, RenderPacing::Native25);
        assert_eq!(pacing.fps(), 25);
        assert_eq!(pacing.label(), "25Hz原生");
        assert_eq!(pacing.alpha(Duration::ZERO), 1.0);
        assert_eq!(pacing.alpha(TICK_DURATION / 2), 1.0);
        assert!(window_title(Mode::LaikaDuel, pacing, true, false)
            .contains("[双Laika] [25Hz原生] [护盾道具乱斗·全伤2次]"));

        pacing.toggle();
        assert_eq!(pacing, RenderPacing::Smooth60);
        assert_eq!(pacing.fps(), 60);

        assert_eq!(
            parse_launch_config(["tank_debug_app", "--60hz"]).pacing,
            RenderPacing::Smooth60
        );
        assert_eq!(
            parse_launch_config(["tank_debug_app", "--90hz"]).pacing,
            RenderPacing::Smooth90
        );
        assert_eq!(
            parse_launch_config(["tank_debug_app", "--120hz"]).pacing,
            RenderPacing::Smooth120
        );
        assert_eq!(
            parse_launch_config(["tank_debug_app", "--25hz"]).pacing,
            RenderPacing::Native25
        );
        assert_eq!(
            parse_launch_config(["tank_debug_app", "--native-25hz"]).pacing,
            RenderPacing::Native25
        );
        let bench_cfg = parse_launch_config(["tank_debug_app", "--bench-render", "--90hz"]);
        assert!(bench_cfg.bench_render);
        assert_eq!(bench_cfg.pacing, RenderPacing::Smooth90);
    }

    #[test]
    fn f5_samples_all_starting_loadouts_and_adds_crates_on_logical_ticks() {
        let mut rules = RoundRules::new(42);
        let mut battle = Battle::new_random_round(2, BattleSettings::default(), None, 52).unwrap();
        rules.start_round(&mut battle);
        assert!(!battle.brawl_shield());
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Bullet && tank.equipment().is_none()));
        assert!(battle.snapshot().crates().is_empty());

        rules.randomized = true;
        let mut weapons = Vec::new();
        let mut mixed = false;
        for _ in 0..64 {
            battle.restart_round().unwrap();
            rules.start_round(&mut battle);
            assert!(battle.brawl_shield());
            let tanks = battle.tanks();
            mixed |= tanks[0].weapon() != tanks[1].weapon();
            for tank in tanks {
                assert_eq!(tank.equipment(), Some(EquipmentKind::Shield));
                assert_ne!(tank.weapon(), WeaponKind::Bullet);
                weapons.push(tank.weapon());
            }
        }
        assert!(mixed);
        assert!(WeaponKind::IMPLEMENTED_SPECIALS
            .iter()
            .all(|weapon| weapons.contains(weapon)));
        assert_eq!(battle.snapshot().crates().len(), 2);
        for tick in 1..=EXTRA_CRATE_INTERVAL {
            battle.step(&[Default::default(); 2]).unwrap();
            rules.spawn_crate_if_due(&mut battle);
            assert_eq!(
                battle.snapshot().crates().len(),
                2 + usize::from(tick == EXTRA_CRATE_INTERVAL)
            );
        }
        rules.randomized = false;
        battle.restart_round().unwrap();
        rules.start_round(&mut battle);
        assert!(!battle.brawl_shield());
        assert!(battle.snapshot().crates().is_empty());
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Bullet && tank.equipment().is_none()));
    }

    #[test]
    fn brawl_cli_flags_and_cricket_title_parse_and_format_cleanly() {
        let brawl_cfg = parse_launch_config([
            "tank_debug_app",
            "--120hz",
            "--brawl",
            "--bot",
            "cmd:python bots/master_4399_bot.py",
            "--name",
            "Master4399",
            "--bot",
            "laika",
            "--name",
            "Laika",
        ]);
        assert!(brawl_cfg.brawl);
        assert_eq!(brawl_cfg.pacing, RenderPacing::Smooth120);
        assert_eq!(brawl_cfg.bots.len(), 2);
        assert!(brawl_cfg.bot_errors.is_empty());

        let items_cfg = parse_launch_config([
            "tank_debug_app",
            "--120hz",
            "--items",
            "--bot=laika",
            "--bot=dummy",
        ]);
        assert!(items_cfg.brawl);
        assert_eq!(items_cfg.pacing, RenderPacing::Smooth120);
        assert_eq!(items_cfg.bots.len(), 2);

        let default_cfg = parse_launch_config(["tank_debug_app", "--bot=laika", "--bot=dummy"]);
        assert!(!default_cfg.brawl);

        let brawl_title =
            cricket_window_title(4, false, false, false, true, RenderPacing::Smooth120, false);
        assert!(brawl_title.contains("[护盾道具乱斗·全伤2次]"));
        assert!(brawl_title.contains("B乱斗 C刷箱"));

        let normal_title =
            cricket_window_title(4, false, false, false, false, RenderPacing::Smooth120, false);
        assert!(normal_title.contains("[标准斗蛐蛐]"));
        assert!(normal_title.contains("B乱斗 C刷箱"));

        let team_title =
            cricket_window_title(4, true, false, false, true, RenderPacing::Smooth120, false);
        assert!(team_title.contains("2v2团队"));
        assert!(team_title.contains("L悬标"));
    }

    #[test]
    fn brawl_round_rules_gives_every_tank_shield_and_special_weapon_in_4p_match() {
        let options = BattleSettings::default().with_crates(CrateSettings::new(5, 0.45));
        let mut battle =
            Battle::new_random_round_with_options(4, options, None, 0x4399).unwrap();
        let mut rules = RoundRules::new(0x4399_u64.rotate_left(1));
        rules.randomized = true;
        let mut seen_weapons = Vec::new();
        let mut rounds_with_two_crates = 0usize;
        for round in 0..24 {
            if round > 0 {
                battle.restart_round().unwrap();
            }
            rules.start_round(&mut battle);
            assert!(battle.brawl_shield());
            assert_eq!(battle.tanks().len(), 4);
            for tank in battle.tanks() {
                assert_eq!(
                    tank.equipment(),
                    Some(EquipmentKind::Shield),
                    "every tank must start with Shield in Brawl mode"
                );
                assert_ne!(
                    tank.weapon(),
                    WeaponKind::Bullet,
                    "every tank must start with a 4399 special weapon in Brawl mode"
                );
                assert!(WeaponKind::IMPLEMENTED_SPECIALS.contains(&tank.weapon()));
                seen_weapons.push(tank.weapon());
            }
            if battle.snapshot().crates().len() == 2 {
                rounds_with_two_crates += 1;
            }
        }
        assert!(rounds_with_two_crates >= 16);
        assert!(WeaponKind::IMPLEMENTED_SPECIALS
            .iter()
            .all(|weapon| seen_weapons.contains(weapon)));

        // On a standard 11x7 arena, Brawl always drops 2 initial crates and continues every 50 ticks.
        let mut standard = Battle::new_random_round_with_options(
            4,
            options,
            Some(MazeOptions::default()),
            0x4399,
        )
        .unwrap();
        rules.start_round(&mut standard);
        assert_eq!(standard.snapshot().crates().len(), 2);
        for tick in 1..=EXTRA_CRATE_INTERVAL {
            standard.step(&[TankInput::default(); 4]).unwrap();
            rules.spawn_crate_if_due(&mut standard);
            assert_eq!(
                standard.snapshot().crates().len(),
                2 + usize::from(tick == EXTRA_CRATE_INTERVAL)
            );
        }
    }

    #[test]
    fn laika_status_labels_are_localized_in_chinese() {
        let cases = [
            (LaikaStatus::Idle, "待命观察"),
            (LaikaStatus::Pursuing, "追击敌方"),
            (LaikaStatus::Collecting, "抢夺道具"),
            (LaikaStatus::Retreating, "战术撤退"),
            (LaikaStatus::Dodging, "闪避弹幕"),
            (LaikaStatus::Recovering, "脱困调整"),
            (LaikaStatus::Aiming, "瞄准锁敌"),
            (LaikaStatus::Firing, "锁定开火!"),
        ];
        for (status, expected) in cases {
            assert_eq!(laika_status_label(status), expected);
        }
    }

    #[test]
    fn stage_point_maps_scaled_window_center_and_corners() {
        let center = Frame::stage_point((WIDTH as f32, HEIGHT as f32), (WIDTH * 2, HEIGHT * 2));
        assert!((center.x - WIDTH as f64 / 2.0).abs() < 1e-4);
        assert!((center.y - HEIGHT as f64 / 2.0).abs() < 1e-4);
        let origin = Frame::stage_point((0.0, 0.0), (WIDTH * 2, HEIGHT * 2));
        assert!(origin.x.abs() < 1e-4 && origin.y.abs() < 1e-4);
    }

    #[test]
    fn game_mode_bots_match_participant_counts_and_ai_slots() {
        let settings = BattleSettings::default();
        assert_eq!(
            bots_for_game_mode(GameMode::VersusLaika, settings)
                .iter()
                .map(Option::is_some)
                .collect::<Vec<_>>(),
            vec![false, true]
        );
        assert_eq!(
            bots_for_game_mode(GameMode::LocalTwo, settings)
                .iter()
                .map(Option::is_some)
                .collect::<Vec<_>>(),
            vec![false, false]
        );
        assert_eq!(
            bots_for_game_mode(GameMode::LocalThree, settings)
                .iter()
                .map(Option::is_some)
                .collect::<Vec<_>>(),
            vec![false, false, false]
        );
        assert_eq!(
            bots_for_game_mode(GameMode::LaikaDuel, settings)
                .iter()
                .map(Option::is_some)
                .collect::<Vec<_>>(),
            vec![true, true]
        );
    }

    #[test]
    fn laika_triple_spawns_three_ai_bots_and_cli_parses_ai_ffa_flags() {
        let settings = BattleSettings::default();
        assert_eq!(
            bots_for_game_mode(GameMode::LaikaTriple, settings)
                .iter()
                .map(Option::is_some)
                .collect::<Vec<_>>(),
            vec![true, true, true]
        );
        let cfg = parse_launch_config([
            "tank_debug_app",
            "--ai-ffa",
            "3",
            "--native-25hz",
            "--seed=42",
            "--classic-ai-pool",
        ]);
        assert_eq!(cfg.mode, GameMode::LaikaTriple);
        assert_eq!(cfg.pacing, RenderPacing::Native25);
        assert_eq!(cfg.seed, Some(42));
        assert!(cfg.classic_ai_pool);
        assert!(!cfg.is_3v3);
    }

    #[test]
    fn bench_render_produces_exact_interpolated_frame_counts_for_60_90_120hz() {
        for (pacing, expected_frames) in [
            (RenderPacing::Smooth60, 12),
            (RenderPacing::Smooth90, 18),
            (RenderPacing::Smooth120, 24),
        ] {
            let (drawn, stats) = run_render_bench_ticks(pacing, 0x4399, 5).unwrap();
            assert_eq!(drawn, expected_frames);
            assert_eq!(stats.frames, expected_frames as u64);
        }
    }

    #[test]
    fn net_client_cli_flags_parse_cleanly() {
        let defaults = parse_launch_config(["tank_debug_app"]);
        assert_eq!(defaults.connect_url, None);
        assert_eq!(defaults.room_id, "lobby");
        assert_eq!(defaults.player_name, "Player");
        assert!(!defaults.spectate);
        assert!(!defaults.host_start);
        assert_eq!(defaults.add_laika, 0);
        assert_eq!(defaults.headless_net_ticks, None);
        assert!(defaults.net_config().is_none());

        let spaced = parse_launch_config([
            "tank_debug_app",
            "--120hz",
            "--connect",
            "ws://127.0.0.1:18080",
            "--room",
            "room4399",
            "--name",
            "Alice",
            "--host-start",
            "--add-laika",
            "2",
            "--headless-net",
            "150",
            "--seed",
            "777",
        ]);
        assert_eq!(spaced.pacing, RenderPacing::Smooth120);
        assert_eq!(spaced.connect_url.as_deref(), Some("ws://127.0.0.1:18080"));
        assert_eq!(spaced.room_id, "room4399");
        assert_eq!(spaced.player_name, "Alice");
        assert!(!spaced.spectate);
        assert!(spaced.host_start);
        assert_eq!(spaced.add_laika, 2);
        assert_eq!(spaced.headless_net_ticks, Some(150));
        let net = spaced.net_config().expect("net config present");
        assert_eq!(net.role, SeatRole::Human);
        assert!(net.host_auto_start);
        assert_eq!(net.add_laika_count, 2);
        assert_eq!(net.host_seed, Some(777));

        let equals = parse_launch_config([
            "tank_debug_app",
            "--90hz",
            "--connect=ws://10.0.0.2:18080",
            "--room=vip",
            "--name=Obs",
            "--spectate",
            "--add-laika=1",
            "--headless-net=40",
        ]);
        assert_eq!(equals.pacing, RenderPacing::Smooth90);
        let net_eq = equals.net_config().expect("net config present");
        assert_eq!(net_eq.url, "ws://10.0.0.2:18080");
        assert_eq!(net_eq.room_id, "vip");
        assert_eq!(net_eq.player_name, "Obs");
        assert_eq!(net_eq.role, SeatRole::Spectator);
        assert_eq!(net_eq.add_laika_count, 1);
        assert_eq!(equals.headless_net_ticks, Some(40));

        assert_eq!(
            parse_launch_config(["tank_debug_app", "--laika-2"]).mode,
            GameMode::LaikaDuel
        );
        assert_eq!(
            parse_launch_config(["tank_debug_app", "--laika-3"]).mode,
            GameMode::LaikaTriple
        );
    }

    #[test]
    fn cricket_replay_and_online_bot_bridge_cli_flags_parse_cleanly() {
        let cricket = parse_launch_config([
            "tank_debug_app",
            "--120hz",
            "--bot",
            "cmd:python bot.py",
            "--bot=laika",
            "--bot",
            "human",
            "--bot",
            "dummy",
            "--name",
            "PyAce",
            "--name=LaikaPro",
            "--record-replay",
            "out/match.ttrep",
            "--bot-timeout-ms",
            "75",
            "--seed",
            "4399",
        ]);
        assert_eq!(cricket.pacing, RenderPacing::Smooth120);
        assert!(cricket.bot_errors.is_empty());
        assert_eq!(
            cricket.bots,
            vec![
                DesktopBotSpec::Arena(BotSpec::Command("python bot.py".to_string())),
                DesktopBotSpec::Arena(BotSpec::Laika),
                DesktopBotSpec::Human,
                DesktopBotSpec::Arena(BotSpec::Dummy),
            ]
        );
        assert_eq!(
            cricket.cricket_names(),
            vec!["PyAce", "LaikaPro", "P3", "Dummy4"]
        );
        assert_eq!(
            cricket.record_replay_path.as_deref(),
            Some(std::path::Path::new("out/match.ttrep"))
        );
        assert_eq!(cricket.bot_timeout_ms, 75);
        assert_eq!(cricket.seed, Some(4399));

        let replay = parse_launch_config([
            "tank_debug_app",
            "--replay=replays/final.ttrep",
            "--bot-timeout-ms=150",
        ]);
        assert_eq!(
            replay.replay_path.as_deref(),
            Some(std::path::Path::new("replays/final.ttrep"))
        );
        assert_eq!(replay.bot_timeout_ms, 150);

        let bridge = parse_launch_config([
            "tank_debug_app",
            "--connect",
            "ws://127.0.0.1:18080",
            "--room",
            "cricket",
            "--name",
            "PyBridge",
            "--bot",
            "cmd:python my_bot.py",
        ]);
        let net = bridge.net_config().expect("online bot bridge net config");
        assert_eq!(net.url, "ws://127.0.0.1:18080");
        assert_eq!(net.room_id, "cricket");
        assert_eq!(net.player_name, "PyBridge");
        assert_eq!(net.role, SeatRole::BotBridge);
        assert_eq!(
            bridge.bots,
            vec![DesktopBotSpec::Arena(BotSpec::Command(
                "python my_bot.py".to_string()
            ))]
        );
    }

    #[test]
    fn cli_parses_2v2_maze_spread_spawns_and_applies_10x7_policy() {
        let cfg = parse_launch_config([
            "tank_debug_app",
            "--120hz",
            "--2v2",
            "--brawl",
            "--maze",
            "10x7",
            "--spread-spawns",
        ]);
        assert!(cfg.team_2v2);
        assert!(cfg.brawl);
        assert!(cfg.spread_spawns);
        assert_eq!(
            cfg.fixed_maze,
            Some(MazeOptions {
                width: 10,
                height: 7,
                open_dead_ends: true,
            })
        );

        let alias = parse_launch_config([
            "tank_debug_app",
            "--team-2v2",
            "--maze=12X9",
        ]);
        assert!(alias.team_2v2);
        assert_eq!(
            alias.fixed_maze,
            Some(MazeOptions {
                width: 12,
                height: 9,
                open_dead_ends: true,
            })
        );

        // Out-of-range maze dimensions are cleanly ignored.
        let invalid = parse_launch_config(["tank_debug_app", "--maze", "15x2"]);
        assert_eq!(invalid.fixed_maze, None);

        // Standalone --2v2 without --bot defaults cleanly to 4-Laika 2v2.
        let prepared = prepare_cricket_launch(alias);
        assert_eq!(prepared.bots.len(), 4);
        assert!(prepared
            .bots
            .iter()
            .all(|spec| *spec == DesktopBotSpec::Arena(BotSpec::Laika)));

        // Automatic 10x7 + open_dead_ends + spread_spawns policy for Brawl, 2v2, and >=4 tanks.
        let ffa4 = parse_launch_config([
            "tank_debug_app",
            "--bot=laika",
            "--bot=laika",
            "--bot=laika",
            "--bot=laika",
        ]);
        let (maze4, spread4, is2v2_4) = cricket_round_policy(&ffa4, 4);
        assert_eq!(maze4, Some(brawl_large_maze()));
        assert!(spread4);
        assert!(!is2v2_4);

        let duel2 = parse_launch_config(["tank_debug_app", "--bot=laika", "--bot=laika"]);
        let (maze2, spread2, is2v2_2) = cricket_round_policy(&duel2, 2);
        assert_eq!(maze2, None);
        assert!(!spread2);
        assert!(!is2v2_2);

        let duel2_brawl =
            parse_launch_config(["tank_debug_app", "--brawl", "--bot=laika", "--bot=laika"]);
        let (maze2b, spread2b, _) = cricket_round_policy(&duel2_brawl, 2);
        assert_eq!(maze2b, Some(brawl_large_maze()));
        assert!(spread2b);
    }

    #[test]
    fn configured_10x7_round_supports_2v2_opposite_spawns_team_scoring_and_spread_ffa() {
        let options = BattleSettings::default().with_crates(CrateSettings::new(5, 0.45));
        let maze_opts = brawl_large_maze();

        // 1. 2v2 opposite-side spawns on 10x7 maze & team victory scoring (Red=scores[0], Blue=scores[2])
        let battle_2v2 =
            Battle::new_configured_round(4, options, Some(maze_opts), 0x2026, true, true).unwrap();
        assert!(battle_2v2.is_team_2v2());
        assert!(battle_2v2.spread_spawns());
        assert_eq!(battle_2v2.maze().dimensions(), (10, 7));
        let snap = battle_2v2.snapshot();
        assert!(snap.is_team_2v2());
        assert_eq!(snap.team_of(0), Some(0));
        assert_eq!(snap.team_of(1), Some(0));
        assert_eq!(snap.team_of(2), Some(1));
        assert_eq!(snap.team_of(3), Some(1));

        let mid_x = f64::from(maze_opts.width) * battle_2v2.maze().scale() * 0.5;
        let red_avg_x = (snap.tanks()[0].pose.position.x + snap.tanks()[1].pose.position.x) * 0.5;
        let blue_avg_x = (snap.tanks()[2].pose.position.x + snap.tanks()[3].pose.position.x) * 0.5;
        assert!(
            (red_avg_x < mid_x && blue_avg_x > mid_x)
                || (blue_avg_x < mid_x && red_avg_x > mid_x),
            "Red team (avg x={red_avg_x:.1}) and Blue team (avg x={blue_avg_x:.1}) should spawn on opposite sides of mid_x={mid_x:.1}"
        );

        // Eliminate both Blue tanks (slots 2 and 3) using DeathRay/debug kills or step until team scores.
        // Force slot 2 & 3 elimination via self-mine or direct Battle state: step with laser/bullets or verify team_of/scores API.
        let mut scored_battle =
            Battle::new_configured_round(4, options, Some(maze_opts), 0x4399, true, true).unwrap();
        // Verify Red vs Blue team victory awards scores[0] or scores[2] once a team is wiped out.
        let mut laikas: Vec<LaikaBot> = (0..4)
            .map(|id| LaikaBot::new(id, BattleSettings::default()))
            .collect();
        let mut saw_team_score = false;
        for _ in 0..900 {
            let s = scored_battle.snapshot();
            let vis = s.visible_for(None);
            let mut inputs = [TankInput::default(); 4];
            if !scored_battle.phase().frozen() {
                for (id, bot) in laikas.iter_mut().enumerate() {
                    // Only let Red team fight so Red wins quickly & deterministically
                    if id < 2 {
                        inputs[id] = bot.input(scored_battle.maze(), &vis);
                    }
                }
            }
            scored_battle.step(&inputs).unwrap();
            let sc = scored_battle.scores();
            if sc[0] > 0 || sc[2] > 0 {
                assert_eq!(sc[1], 0, "Red #2 slot score stays 0 in 2v2");
                assert_eq!(sc[3], 0, "Blue #2 slot score stays 0 in 2v2");
                saw_team_score = true;
                break;
            }
        }
        assert!(
            saw_team_score,
            "2v2 match should award team victory to scores[0] or scores[2]"
        );

        // 2. Spread FFA spawns on 10x7 maze: verify every pair of tanks starts >= 4 BFS cells apart!
        let ffa =
            Battle::new_configured_round(4, options, Some(maze_opts), 0x7777, true, false).unwrap();
        assert!(!ffa.is_team_2v2());
        assert!(ffa.spread_spawns());
        let maze = ffa.maze();
        let scale = maze.scale();
        let cells: Vec<(u32, u32)> = ffa
            .snapshot()
            .tanks()
            .iter()
            .map(|t| {
                (
                    (t.pose.position.x / scale).floor() as u32,
                    (t.pose.position.y / scale).floor() as u32,
                )
            })
            .collect();
        let bfs_dist = |a: (u32, u32), b: (u32, u32)| -> usize {
            use std::collections::VecDeque;
            let (w, h) = maze.dimensions();
            let mut dist = vec![usize::MAX; (w * h) as usize];
            let idx = |(x, y): (u32, u32)| (y * w + x) as usize;
            let mut q = VecDeque::new();
            dist[idx(a)] = 0;
            q.push_back(a);
            while let Some((cx, cy)) = q.pop_front() {
                let d = dist[idx((cx, cy))];
                if (cx, cy) == b {
                    return d;
                }
                let cur = tank_core::Cell::new(cx, cy);
                for (nx, ny) in [
                    (cx.wrapping_sub(1), cy),
                    (cx + 1, cy),
                    (cx, cy.wrapping_sub(1)),
                    (cx, cy + 1),
                ] {
                    if nx < w && ny < h {
                        let next = tank_core::Cell::new(nx, ny);
                        if maze.has_passage(cur, next) && dist[idx((nx, ny))] == usize::MAX {
                            dist[idx((nx, ny))] = d + 1;
                            q.push_back((nx, ny));
                        }
                    }
                }
            }
            usize::MAX
        };
        for i in 0..cells.len() {
            for j in (i + 1)..cells.len() {
                let d = bfs_dist(cells[i], cells[j]);
                assert!(
                    d >= 4,
                    "spread FFA spawns {:?} and {:?} must be >= 4 BFS cells apart, got {d}",
                    cells[i],
                    cells[j]
                );
            }
        }
    }

    #[test]
    fn render_light_4399_desktop_menu_and_side_rail_preview_png() {
        use crate::interpolate::RenderFrame;
        use crate::menus::MenuTab;

        let mut menu = MenuOverlayState::default();
        let battle = menu
            .preferences()
            .new_random_battle(GameMode::VersusLaika, None, 0x4399)
            .unwrap();
        let snap = battle.snapshot();
        menu.start_match(GameMode::VersusLaika, &snap);
        menu.sync_runtime(RuntimeUiState {
            brawl_active: true,
            audio_muted: false,
            pacing_index: 1,
            pacing_short: "120Hz",
            trails_enabled: true,
            label_mode_short: "透标",
            in_replay: false,
            active_replay_name: None,
        });
        menu.set_duel_bot(BotKind::Master4399);
        menu.set_duel_brawl(true);
        menu.open_tab(MenuTab::Duel);

        let mut frame = Frame::new().unwrap();
        let win = (1280, 720);
        frame
            .draw_with_menu(RenderFrame::still(&snap), false, None, Some(&menu), win)
            .unwrap();

        let scratch_dir = PathBuf::from(
            r"C:\Users\Administrator\.gemini\antigravity\brain\229e06ff-3ead-4a17-8d0b-a38d4bb696aa\scratch",
        );
        let _ = std::fs::create_dir_all(&scratch_dir);
        let out_tab1 = scratch_dir.join("desktop_menu_preview.png");
        frame.save_png(&out_tab1).unwrap();
        assert!(out_tab1.is_file());

        // Also render Tab 2 (多人/乱斗) preview for visual verification
        menu.open_tab(MenuTab::Multi);
        frame
            .draw_with_menu(RenderFrame::still(&snap), false, None, Some(&menu), win)
            .unwrap();
        let out_tab2 = scratch_dir.join("desktop_menu_tab2_preview.png");
        frame.save_png(&out_tab2).unwrap();
        assert!(out_tab2.is_file());
    }

    #[test]
    fn sixteen_player_custom_teams_cli_maze_policy_and_preview_pngs() {
        use crate::interpolate::RenderFrame;
        use crate::menus::MenuTab;

        // 1. CLI --teams parsing & auto mega-maze policy (9..=12 -> 12x8, 13..=16 -> 14x9)
        let teams_8v8_str = "0,0,0,0,0,0,0,0,1,1,1,1,1,1,1,1";
        let cli = parse_launch_config(["tank_debug_app", "--teams", teams_8v8_str, "--brawl"]);
        assert_eq!(
            cli.custom_teams,
            Some(vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1])
        );
        let prepared = prepare_cricket_launch(cli);
        assert_eq!(prepared.bots.len(), 16);
        let (maze16, spread16, is2v2_16) = cricket_round_policy(&prepared, 16);
        assert_eq!(maze16, Some(mega_maze_14x9()));
        assert!(spread16);
        assert!(!is2v2_16);

        let cli10 = parse_launch_config(["tank_debug_app", "--teams=0,0,0,0,0,1,1,1,1,1"]);
        let (maze10, spread10, _) = cricket_round_policy(&cli10, 10);
        assert_eq!(maze10, Some(big_maze_12x8()));
        assert!(spread10);

        // Invalid single-team spec is cleanly rejected
        let single_team = parse_launch_config(["tank_debug_app", "--teams=0,0,0,0"]);
        assert_eq!(single_team.custom_teams, None);

        // 2. Build 16-player 8v8 Custom Team battle via Menu preset
        let mut menu = MenuOverlayState::default();
        menu.open_tab(MenuTab::Multi);
        menu.apply_preset_8v8();
        let cfg = menu.build_multi_config();
        assert_eq!(cfg.slots.len(), 16);
        assert_eq!(
            cfg.custom_teams.as_deref(),
            Some(&[0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1][..])
        );

        let mut battle = build_battle_for_match(menu.preferences(), &cfg, None, 0x1688).unwrap();
        assert_eq!(battle.tanks().len(), 16);
        assert_eq!(battle.maze().dimensions(), (14, 9));
        let snap0 = battle.snapshot();
        for i in 0..8 {
            assert_eq!(snap0.team_of(i), Some(0));
        }
        for i in 8..16 {
            assert_eq!(snap0.team_of(i), Some(1));
        }

        // Advance a few ticks with Laika bots so tanks move & fire on the live 14x9 battlefield
        let mut bots: Vec<LaikaBot> = (0..16)
            .map(|id| LaikaBot::new(id, BattleSettings::default()).with_round_start_seed(0x1688))
            .collect();
        battle.set_brawl_shield(true);
        for id in [0usize, 2, 8, 10] {
            battle.set_equipment(id, Some(EquipmentKind::Shield));
        }
        battle.debug_set_weapon(0, WeaponKind::Laser);
        battle.debug_set_weapon(8, WeaponKind::Frag);
        battle.debug_spawn_crate();
        battle.debug_spawn_crate();

        for _ in 0..18 {
            let cur = battle.snapshot();
            let vis = cur.visible_for(None);
            let threats = WorldThreats::from_snapshot(battle.maze(), &vis);
            let inputs: Vec<TankInput> = bots
                .iter_mut()
                .map(|b| b.decide_snapshot_with_threats(battle.maze(), &vis, &threats))
                .collect();
            battle.step(&inputs).unwrap();
        }
        let live_snap = battle.snapshot();

        let names: Vec<String> = (0..16)
            .map(|i| match i {
                0 => "玩家 1".to_string(),
                1 => "Master4399".to_string(),
                2 => "Sniper".to_string(),
                8 => "Rusher".to_string(),
                9 => "Trapper".to_string(),
                _ => format!("Laika {}", i + 1),
            })
            .collect();
        let mut overlay = SpectatorOverlay::new(names.clone(), true);
        overlay.label_mode = LabelMode::FloatingTranslucent;
        overlay.set_thought(1, Some("激光预判封路".to_string()));
        overlay.set_thought(8, Some("强攻破防!".to_string()));

        let scratch_dir = PathBuf::from(
            r"C:\Users\Administrator\.gemini\antigravity\brain\229e06ff-3ead-4a17-8d0b-a38d4bb696aa\scratch",
        );
        let _ = std::fs::create_dir_all(&scratch_dir);
        let win = (1280, 720);
        let mut frame = Frame::new().unwrap();

        // Preview 1: Live 16-tank 8v8 (14x9 maze) battlefield with team-colored tanks, translucent tags & team HUD
        frame
            .render_with_spectator(
                RenderFrame::still(&live_snap),
                false,
                None,
                None,
                Some(&overlay),
                win,
            )
            .unwrap();
        let arena_png = scratch_dir.join("desktop_16p_arena_preview.png");
        frame.save_png(&arena_png).unwrap();
        assert!(arena_png.is_file());

        // Preview 2: Tab 2 showing 16-player 8v8 Custom Team Roster with clickable team pills
        menu.sync_runtime(RuntimeUiState {
            brawl_active: true,
            audio_muted: false,
            pacing_index: 1,
            pacing_short: "120Hz",
            trails_enabled: false,
            label_mode_short: "透标",
            in_replay: false,
            active_replay_name: None,
        });
        menu.open_tab(MenuTab::Multi);
        menu.apply_preset_8v8();
        frame
            .render_with_spectator(
                RenderFrame::still(&live_snap),
                false,
                None,
                Some(&menu),
                Some(&overlay),
                win,
            )
            .unwrap();
        let menu_png = scratch_dir.join("desktop_16p_menu_preview.png");
        frame.save_png(&menu_png).unwrap();
        assert!(menu_png.is_file());

        // 3. Also verify 16-player FFA (2-row compact scoreboard) renders cleanly without panic!
        let ffa16 = Battle::new_configured_round(
            16,
            BattleSettings::default().with_crates(CrateSettings::default()),
            Some(mega_maze_14x9()),
            0x9916,
            true,
            false,
        )
        .unwrap();
        let ffa_snap = ffa16.snapshot();
        let ffa_overlay = SpectatorOverlay::new((1..=16).map(|i| format!("P{i}")).collect(), true);
        frame
            .render_with_spectator(
                RenderFrame::still(&ffa_snap),
                false,
                None,
                None,
                Some(&ffa_overlay),
                win,
            )
            .unwrap();
    }
}
