//! 桌面试驾的窗口、按键与固定步长驱动。

#![deny(unsafe_code)]

mod arena_menu;
mod assets;
mod async_bots;
mod audio;
mod input;
mod interpolate;
mod menus;
mod net_client;
mod render;
mod spectator;
mod theme;

use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use tank_ai::{LaikaBot, WorldThreats};
use tank_core::config::{TICK_DURATION, TICK_HZ};
use std::path::PathBuf;
use tank_arena::replay_io::ArenaReplay;
use tank_arena::subprocess::SubprocessBot;
use tank_core::{
    Battle, BattleOptions, BattleSettings, EquipmentKind, FriendlyFirePolicy, GameRng, MazeOptions,
    MazeSymmetry, SplitMix64, TankInput, TeamPingBoard, WeaponKind, MAX_TANKS,
};
use tank_net::SeatRole;

use crate::arena_menu::{ArenaSettingsSnapshot, MenuTab, SeatKind, SeatSpec, UnifiedMenuAction, UnifiedMenuState};
use crate::async_bots::AsyncBotPool;
use crate::input::{mouse_to_tank_input, KeyEvents, Keyboard};
use crate::interpolate::Snapshots;
use crate::menus::{GameMode, MenuEvent, MenuKey, MenuOverlayState};
use crate::net_client::{decide_bridge_bot, NetConfig, NetEvent, NetSession, NetTransport};
use crate::render::{
    infer_tactical_thought, left_sidebar_tank_click, replay_bar_click, replay_bar_timeline_ratio,
    right_sidebar_sandbox_click, ArenaHudInfo, Frame, ReplayBarAction, HEIGHT, WIDTH,
};
use crate::spectator::{ReplayPlayer, SpectatorCamera, TakeoverSession};
use crate::theme::ThemeRegistry;

const MAX_ACCUMULATED: Duration = Duration::from_millis(5 * tank_core::config::TICK_MILLIS);
const EXTRA_CRATE_INTERVAL: u64 = TICK_HZ as u64;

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
    #[default]
    Interpolated,
    Interpolated120,
    Native,
}

impl RenderPacing {
    fn toggle(&mut self) {
        *self = match self {
            Self::Interpolated => Self::Interpolated120,
            Self::Interpolated120 => Self::Native,
            Self::Native => Self::Interpolated,
        };
    }

    fn fps(self) -> usize {
        match self {
            Self::Interpolated => 60,
            Self::Interpolated120 => 120,
            Self::Native => TICK_HZ as usize,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Interpolated => "60Hz插值",
            Self::Interpolated120 => "120Hz插值",
            Self::Native => "25Hz原生",
        }
    }

    fn alpha(self, accumulated: Duration) -> f64 {
        match self {
            Self::Interpolated | Self::Interpolated120 => {
                accumulated.div_duration_f64(TICK_DURATION).min(1.0)
            }
            Self::Native => 1.0,
        }
    }
}

fn large_maze_options(seed: u64) -> MazeOptions {
    let mut rng = SplitMix64::new(seed ^ 0x9e37_79b9_7f4a_7c15);
    MazeOptions {
        width: 10 + rng.rand_int(3),
        height: 9 + rng.rand_int(2),
        ..MazeOptions::default()
    }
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

    fn start_round(&mut self, battle: &mut Battle) {
        self.next_crate_tick = battle.tick();
        if !self.randomized {
            return;
        }
        if battle.tanks().len() == 6 {
            let pool = [
                WeaponKind::Frag,
                WeaponKind::Gatling,
                WeaponKind::Homing,
                WeaponKind::DeathRay,
                WeaponKind::Mine,
                WeaponKind::RcMissile,
            ];
            for id in 0..battle.tanks().len() {
                let choice = self.rng.rand_int(pool.len() as u32) as usize;
                battle.debug_set_weapon(id, pool[choice]);
                battle.set_equipment(id, Some(EquipmentKind::Shield));
            }
        } else {
            let specials = WeaponKind::IMPLEMENTED_SPECIALS;
            for id in 0..battle.tanks().len() {
                let choice = self.rng.rand_int(specials.len() as u32 + 1) as usize;
                if let Some(&weapon) = specials.get(choice) {
                    battle.debug_set_weapon(id, weapon);
                    if self.rng.rand_int(3) == 0 {
                        battle.set_equipment(id, Some(EquipmentKind::Shield));
                    }
                } else {
                    battle.set_equipment(id, Some(EquipmentKind::ElToro));
                }
            }
        }
        self.spawn_crate_if_due(battle);
    }

    fn spawn_crate_if_due(&mut self, battle: &mut Battle) {
        if self.randomized && !battle.phase().frozen() && battle.tick() >= self.next_crate_tick {
            battle.debug_spawn_crate();
            self.next_crate_tick = battle.tick() + EXTRA_CRATE_INTERVAL;
        }
    }
}

#[cfg(test)]
fn window_title_text(
    mode_label: &str,
    pacing: RenderPacing,
    randomized: bool,
    muted: bool,
) -> String {
    window_title_with_theme(mode_label, pacing, randomized, muted, "经典 4399")
}

fn window_title_with_theme(
    mode_label: &str,
    pacing: RenderPacing,
    randomized: bool,
    muted: bool,
    theme_name: &str,
) -> String {
    let round = if randomized {
        "随机道具乱斗"
    } else {
        "标准开局"
    };
    let sound = if muted { "静音" } else { "音效开" };
    format!(
        "坦克对战 [{mode_label}] [{}] [{round}] [{sound}] [主题:{theme_name}] | P/Tab探针 N切模式 V皮肤/透视 F帧率 F6主题 B乱斗 U静音 G菜单/接管 T设置 R重开",
        pacing.label()
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WaveA0LaunchOpts {
    lives: u8,
    symmetry: MazeSymmetry,
    airdrop: bool,
    storm_start_tick: Option<u32>,
    mine_limit: Option<u8>,
    mine_ttl: Option<u32>,
}

impl Default for WaveA0LaunchOpts {
    fn default() -> Self {
        Self {
            lives: 1,
            symmetry: MazeSymmetry::None,
            airdrop: false,
            storm_start_tick: None,
            mine_limit: None,
            mine_ttl: None,
        }
    }
}

impl WaveA0LaunchOpts {
    fn has_overrides(&self) -> bool {
        self.lives > 1
            || self.symmetry != MazeSymmetry::None
            || self.airdrop
            || self.storm_start_tick.is_some()
            || self.mine_limit.is_some()
            || self.mine_ttl.is_some()
    }

    fn apply_to(&self, opts: &mut BattleOptions) {
        opts.lives_per_tank = self.lives.clamp(1, 5);
        opts.symmetry = self.symmetry;
        opts.airdrop_enabled = self.airdrop;
        opts.storm_start_tick = self.storm_start_tick;
        opts.mine_limit_per_tank = self.mine_limit;
        opts.mine_ttl_ticks = self.mine_ttl;
    }
}

fn parse_symmetry_arg(raw: &str) -> MazeSymmetry {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mirrorx" | "mirror_x" | "mirror-x" => MazeSymmetry::MirrorX,
        "point180" | "point_180" | "point-180" | "180" => MazeSymmetry::Point180,
        _ => MazeSymmetry::None,
    }
}

#[cfg(test)]
fn window_title(mode: Mode, pacing: RenderPacing, randomized: bool, muted: bool) -> String {
    window_title_text(mode.label(), pacing, randomized, muted)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LaunchConfig {
    mode: GameMode,
    seed: Option<u64>,
    native_25hz: bool,
    fps_120hz: bool,
    classic_ai_pool: bool,
    is_3v3: bool,
    arena_tanks: Option<usize>,
    replay_path: Option<PathBuf>,
    bot_cmds: Vec<String>,
    human_p1: bool,
    mouse_mode: bool,
    delay_ticks: usize,
    seat_specs: Vec<SeatSpec>,
    render_png: Option<PathBuf>,
    render_seq_dir: Option<PathBuf>,
    seq_step: usize,
    demo_weapons: bool,
    render_frames: usize,
    render_menu_tab: Option<MenuTab>,
    bench_render: bool,
    show_labels: bool,
    follow_slot: Option<usize>,
    initial_zoom_x100: Option<u32>,
    seek_frame: Option<usize>,
    connect_url: Option<String>,
    net_room: String,
    net_name: Option<String>,
    net_team: Option<u8>,
    net_spectate: bool,
    host_auto_start: bool,
    add_laika_count: usize,
    headless_net_ticks: Option<u64>,
    lives: u8,
    symmetry: MazeSymmetry,
    airdrop: bool,
    storm_start_tick: Option<u32>,
    mine_limit: Option<u8>,
    mine_ttl: Option<u32>,
    theme: Option<String>,
    super_overlay: bool,
    no_pings: bool,
}

impl LaunchConfig {
    fn wave_a0_opts(&self) -> WaveA0LaunchOpts {
        WaveA0LaunchOpts {
            lives: self.lives,
            symmetry: self.symmetry,
            airdrop: self.airdrop,
            storm_start_tick: self.storm_start_tick,
            mine_limit: self.mine_limit,
            mine_ttl: self.mine_ttl,
        }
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
        native_25hz: false,
        fps_120hz: false,
        classic_ai_pool: false,
        is_3v3: false,
        arena_tanks: None,
        replay_path: None,
        bot_cmds: Vec::new(),
        human_p1: false,
        mouse_mode: false,
        delay_ticks: 0,
        seat_specs: Vec::new(),
        render_png: None,
        render_seq_dir: None,
        seq_step: 25,
        demo_weapons: false,
        render_frames: 180,
        render_menu_tab: None,
        bench_render: false,
        show_labels: false,
        follow_slot: None,
        initial_zoom_x100: None,
        seek_frame: None,
        connect_url: None,
        net_room: "lobby".to_string(),
        net_name: None,
        net_team: None,
        net_spectate: false,
        host_auto_start: false,
        add_laika_count: 0,
        headless_net_ticks: None,
        lives: 1,
        symmetry: MazeSymmetry::None,
        airdrop: false,
        storm_start_tick: None,
        mine_limit: None,
        mine_ttl: None,
        theme: None,
        super_overlay: false,
        no_pings: false,
    };
    let mut iter = args.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        let s = arg.as_ref();
        if s == "--3v3" {
            cfg.mode = GameMode::TeamThree;
            cfg.is_3v3 = true;
        } else if s == "--native-25hz" {
            cfg.native_25hz = true;
            cfg.fps_120hz = false;
        } else if s == "--120hz" || s == "--fps=120" {
            cfg.fps_120hz = true;
            cfg.native_25hz = false;
        } else if s == "--classic-ai-pool" {
            cfg.classic_ai_pool = true;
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
        } else if s == "--arena" {
            let n = iter
                .next()
                .and_then(|v| v.as_ref().parse::<usize>().ok())
                .unwrap_or(8)
                .clamp(2, MAX_TANKS);
            cfg.arena_tanks = Some(n);
            cfg.fps_120hz = true;
        } else if let Some(val) = s.strip_prefix("--arena=") {
            let n = val.parse::<usize>().unwrap_or(8).clamp(2, MAX_TANKS);
            cfg.arena_tanks = Some(n);
            cfg.fps_120hz = true;
        } else if s == "--replay" {
            if let Some(val) = iter.next() {
                cfg.replay_path = Some(PathBuf::from(val.as_ref()));
                cfg.fps_120hz = true;
            }
        } else if s == "--bot" {
            if let Some(val) = iter.next() {
                cfg.bot_cmds.push(val.as_ref().to_string());
            }
        } else if s == "--human" {
            cfg.human_p1 = true;
        } else if s == "--mouse" {
            cfg.mouse_mode = true;
        } else if s == "--delay" {
            if let Some(val) = iter.next() {
                cfg.delay_ticks = val.as_ref().parse::<usize>().unwrap_or(0);
            }
        } else if s == "--render-png" {
            if let Some(val) = iter.next() {
                cfg.render_png = Some(PathBuf::from(val.as_ref()));
            }
        } else if s == "--render-seq" {
            if let Some(val) = iter.next() {
                cfg.render_seq_dir = Some(PathBuf::from(val.as_ref()));
            }
        } else if s == "--seq-step" {
            if let Some(val) = iter.next() {
                cfg.seq_step = val.as_ref().parse::<usize>().unwrap_or(25).max(1);
            }
        } else if s == "--demo-weapons" {
            cfg.demo_weapons = true;
        } else if s == "--seat" {
            if let Some(val) = iter.next() {
                if let Some(kind) = SeatSpec::parse_cli(val.as_ref()) {
                    cfg.seat_specs.push(kind);
                    cfg.fps_120hz = true;
                }
            }
        } else if s == "--menu-tab" {
            if let Some(val) = iter.next() {
                cfg.render_menu_tab = match val.as_ref() {
                    "seats" => Some(MenuTab::Seats),
                    "settings" => Some(MenuTab::Settings),
                    "keybinds" => Some(MenuTab::Keybinds),
                    _ => None,
                };
            }
        } else if s == "--frames" {
            if let Some(val) = iter.next() {
                cfg.render_frames = val.as_ref().parse::<usize>().unwrap_or(180);
            }
        } else if s == "--bench-render" {
            cfg.bench_render = true;
        } else if s == "--labels" {
            cfg.show_labels = true;
        } else if s == "--follow" {
            if let Some(val) = iter.next() {
                cfg.follow_slot = val.as_ref().parse::<usize>().ok();
            }
        } else if s == "--zoom" {
            if let Some(val) = iter.next() {
                if let Ok(z) = val.as_ref().parse::<f32>() {
                    cfg.initial_zoom_x100 = Some((z.clamp(1.0, 3.0) * 100.0).round() as u32);
                }
            }
        } else if s == "--seek" {
            if let Some(val) = iter.next() {
                cfg.seek_frame = val.as_ref().parse::<usize>().ok();
            }
        } else if s == "--connect" {
            if let Some(val) = iter.next() {
                cfg.connect_url = Some(val.as_ref().to_string());
                cfg.fps_120hz = true;
            }
        } else if let Some(val) = s.strip_prefix("--connect=") {
            if !val.is_empty() {
                cfg.connect_url = Some(val.to_string());
                cfg.fps_120hz = true;
            }
        } else if s == "--room" {
            if let Some(val) = iter.next() {
                let r = val.as_ref().trim();
                if !r.is_empty() {
                    cfg.net_room = r.to_string();
                }
            }
        } else if let Some(val) = s.strip_prefix("--room=") {
            let r = val.trim();
            if !r.is_empty() {
                cfg.net_room = r.to_string();
            }
        } else if s == "--name" {
            if let Some(val) = iter.next() {
                let n = val.as_ref().trim();
                if !n.is_empty() {
                    cfg.net_name = Some(n.to_string());
                }
            }
        } else if let Some(val) = s.strip_prefix("--name=") {
            let n = val.trim();
            if !n.is_empty() {
                cfg.net_name = Some(n.to_string());
            }
        } else if s == "--net-team" {
            if let Some(val) = iter.next() {
                cfg.net_team = val
                    .as_ref()
                    .parse::<u8>()
                    .ok()
                    .filter(|t| (1..=4).contains(t));
            }
        } else if let Some(val) = s.strip_prefix("--net-team=") {
            cfg.net_team = val.parse::<u8>().ok().filter(|t| (1..=4).contains(t));
        } else if s == "--spectate" {
            cfg.net_spectate = true;
        } else if s == "--host-start" {
            cfg.host_auto_start = true;
        } else if s == "--add-laika" {
            if let Some(val) = iter.next() {
                cfg.add_laika_count = val.as_ref().parse::<usize>().unwrap_or(0).min(MAX_TANKS);
            }
        } else if let Some(val) = s.strip_prefix("--add-laika=") {
            cfg.add_laika_count = val.parse::<usize>().unwrap_or(0).min(MAX_TANKS);
        } else if s == "--headless-net" {
            if let Some(val) = iter.next() {
                cfg.headless_net_ticks = Some(val.as_ref().parse::<u64>().unwrap_or(0));
            } else {
                cfg.headless_net_ticks = Some(0);
            }
        } else if let Some(val) = s.strip_prefix("--headless-net=") {
            cfg.headless_net_ticks = Some(val.parse::<u64>().unwrap_or(0));
        } else if s == "--lives" {
            if let Some(val) = iter.next() {
                if let Ok(n) = val.as_ref().parse::<u8>() {
                    cfg.lives = n.clamp(1, 5);
                }
            }
        } else if let Some(val) = s.strip_prefix("--lives=") {
            if let Ok(n) = val.parse::<u8>() {
                cfg.lives = n.clamp(1, 5);
            }
        } else if s == "--symmetry" {
            if let Some(val) = iter.next() {
                cfg.symmetry = parse_symmetry_arg(val.as_ref());
            }
        } else if let Some(val) = s.strip_prefix("--symmetry=") {
            cfg.symmetry = parse_symmetry_arg(val);
        } else if s == "--airdrop" {
            cfg.airdrop = true;
        } else if s == "--storm" {
            if let Some(val) = iter.next() {
                cfg.storm_start_tick = val.as_ref().parse::<u32>().ok();
            }
        } else if let Some(val) = s.strip_prefix("--storm=") {
            cfg.storm_start_tick = val.parse::<u32>().ok();
        } else if s == "--mine-limit" {
            if let Some(val) = iter.next() {
                cfg.mine_limit = val.as_ref().parse::<u8>().ok().filter(|&n| n > 0);
            }
        } else if let Some(val) = s.strip_prefix("--mine-limit=") {
            cfg.mine_limit = val.parse::<u8>().ok().filter(|&n| n > 0);
        } else if s == "--mine-ttl" {
            if let Some(val) = iter.next() {
                cfg.mine_ttl = val.as_ref().parse::<u32>().ok().filter(|&t| t > 0);
            }
        } else if let Some(val) = s.strip_prefix("--mine-ttl=") {
            cfg.mine_ttl = val.parse::<u32>().ok().filter(|&t| t > 0);
        } else if s == "--theme" {
            if let Some(val) = iter.next() {
                let t = val.as_ref().trim();
                if !t.is_empty() {
                    cfg.theme = Some(t.to_string());
                }
            }
        } else if let Some(val) = s.strip_prefix("--theme=") {
            let t = val.trim();
            if !t.is_empty() {
                cfg.theme = Some(t.to_string());
            }
        } else if s == "--super-overlay" {
            cfg.super_overlay = true;
        } else if s == "--no-pings" {
            cfg.no_pings = true;
        }
    }
    cfg
}

fn build_net_config(launch: &LaunchConfig) -> Option<NetConfig> {
    let url = launch.connect_url.as_ref()?.clone();
    let role = if launch.net_spectate {
        SeatRole::Spectator
    } else if !launch.bot_cmds.is_empty() {
        SeatRole::BotBridge
    } else {
        SeatRole::Human
    };
    let player_name = launch.net_name.clone().unwrap_or_else(|| {
        if role == SeatRole::BotBridge {
            "Bot".to_string()
        } else {
            "Player".to_string()
        }
    });
    let max_tanks = launch
        .arena_tanks
        .map_or(8, |n| n.clamp(2, MAX_TANKS) as u8);
    Some(NetConfig {
        url,
        room_id: launch.net_room.clone(),
        player_name,
        role,
        preferred_team: launch.net_team,
        host_auto_start: launch.host_auto_start,
        add_laika_count: launch.add_laika_count,
        arena_balanced: true,
        friendly_fire: FriendlyFirePolicy::Full,
        max_tanks,
        seed: launch.seed,
    })
}

fn ensure_net_bridge_bot(
    bridge_bot: &mut Option<(u8, SubprocessBot)>,
    slot: u8,
    cmd: &str,
    name: &str,
    delay_ticks: usize,
) {
    let needs_spawn = match bridge_bot.as_mut() {
        Some((cur_slot, bot)) => *cur_slot != slot || bot.exited_early().is_some(),
        None => true,
    };
    if needs_spawn {
        match SubprocessBot::spawn(name, usize::from(slot), cmd, 25, delay_ticks) {
            Ok(bot) => *bridge_bot = Some((slot, bot)),
            Err(err) => {
                eprintln!("启动联机本地 SDK Bot 失败 ({cmd}): {err}");
                *bridge_bot = None;
            }
        }
    }
}

fn step_net_bridge_bot(
    session: &mut NetSession,
    bridge_bot: &mut Option<(u8, SubprocessBot)>,
    bot_cmd: Option<&str>,
    delay_ticks: usize,
) {
    if !session.in_match {
        return;
    }
    let Some(slot) = session.your_slot else {
        return;
    };
    let Some(cmd) = bot_cmd else {
        return;
    };
    ensure_net_bridge_bot(
        bridge_bot,
        slot,
        cmd,
        &session.config.player_name,
        delay_ticks,
    );
    let Some(battle) = session.battle.as_ref() else {
        return;
    };
    let alive = battle
        .tanks()
        .get(usize::from(slot))
        .is_some_and(|t| t.is_alive());
    if alive && !battle.phase().frozen() {
        if let Some((_, bot)) = bridge_bot.as_mut() {
            let snap = battle.snapshot();
            let (inp, ping) = decide_bridge_bot(bot, &snap, session.ping_board.all(), 25);
            session.queue_input(inp, ping);
            return;
        }
    }
    session.queue_input(TankInput::default(), None);
}

fn run_headless_net(
    net_cfg: NetConfig,
    bot_cmd: Option<String>,
    delay_ticks: usize,
    target_ticks: u64,
) -> Result<(), Box<dyn Error>> {
    let transport = NetTransport::connect(net_cfg.url.clone());
    let mut session = NetSession::new(net_cfg);
    let mut bridge_bot: Option<(u8, SubprocessBot)> = None;
    let start = Instant::now();

    loop {
        let now_ms = start.elapsed().as_millis() as u64;
        session.maybe_send_ping(now_ms);
        session.flush_to(&transport);

        let first = match transport.recv_timeout(Duration::from_millis(20)) {
            Ok(ev) => Some(ev),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                Some(NetEvent::Disconnected("网络线程已退出".to_string()))
            }
        };

        let mut need_decision = false;
        if let Some(ev) = first {
            let out = session.handle_event(ev, start.elapsed().as_millis() as u64);
            need_decision |= out.match_started || out.ticked || out.snapshot_restored;
            while let Some(extra) = transport.try_recv() {
                let out2 = session.handle_event(extra, start.elapsed().as_millis() as u64);
                need_decision |= out2.match_started || out2.ticked || out2.snapshot_restored;
            }
        }

        if need_decision && session.in_match {
            match session.config.role {
                SeatRole::BotBridge => {
                    step_net_bridge_bot(
                        &mut session,
                        &mut bridge_bot,
                        bot_cmd.as_deref(),
                        delay_ticks,
                    );
                }
                SeatRole::Human => {
                    session.queue_input(TankInput::default(), None);
                }
                SeatRole::ServerLaika | SeatRole::Spectator => {}
            }
            session.flush_to(&transport);
        }

        if session.is_disconnected() {
            break;
        }
        if target_ticks > 0 && session.ticks_received >= target_ticks {
            break;
        }
    }

    println!("{}", session.summary_json());
    if !session.ever_connected {
        let reason = session
            .last_error
            .unwrap_or_else(|| "未能连接到联机服务器".to_string());
        return Err(reason.into());
    }
    Ok(())
}

#[allow(clippy::type_complexity)]
fn rebuild_from_seats(
    seats: &[SeatSpec],
    settings: ArenaSettingsSnapshot,
    wave_a0: WaveA0LaunchOpts,
    seed: u64,
) -> Result<(Battle, Vec<Option<LaikaBot>>, Vec<Option<SubprocessBot>>, Arc<[String]>), Box<dyn Error>> {
    let n = seats.len().clamp(2, MAX_TANKS);
    let maze_opts = MazeOptions::for_arena(n);
    let mut battle_opts = BattleOptions::arena(n);
    for (i, s) in seats.iter().take(n).enumerate() {
        battle_opts.teams[i] = s.team;
    }
    if !settings.arena_balanced {
        battle_opts.rule_profile = tank_core::RuleProfile::Classic4399;
        battle_opts.friendly_fire = tank_core::FriendlyFirePolicy::Full;
    }
    wave_a0.apply_to(&mut battle_opts);
    let battle =
        Battle::new_random_round_with_options(n, battle_opts, Some(maze_opts), seed)?;
    let mut laika_bots = Vec::with_capacity(n);
    let mut ext_bots = Vec::with_capacity(n);
    let mut names = Vec::with_capacity(n);
    for (slot, seat) in seats.iter().take(n).enumerate() {
        names.push(seat.kind.hud_name(slot));
        if let Some(cmd) = seat.kind.external_cmd() {
            match SubprocessBot::spawn(
                seat.kind.hud_name(slot),
                slot,
                cmd,
                25,
                settings.delay_ticks,
            ) {
                Ok(bot) => {
                    laika_bots.push(None);
                    ext_bots.push(Some(bot));
                }
                Err(err) => {
                    eprintln!("启动外部 Bot 失败 ({cmd}): {err}，该席位自动降级为 Laika");
                    laika_bots.push(Some(
                        LaikaBot::new(slot, battle_opts.battle).with_round_start_pause(),
                    ));
                    ext_bots.push(None);
                }
            }
        } else if seat.kind == SeatKind::Laika {
            laika_bots.push(Some(
                LaikaBot::new(slot, battle_opts.battle).with_round_start_pause(),
            ));
            ext_bots.push(None);
        } else {
            laika_bots.push(None);
            ext_bots.push(None);
        }
    }
    Ok((battle, laika_bots, ext_bots, Arc::from(names)))
}

fn apply_sandbox_item_index(battle: &mut Battle, seats: &[SeatSpec], index: usize) -> bool {
    const WEAPONS: [WeaponKind; 8] = [
        WeaponKind::Bullet,
        WeaponKind::Laser,
        WeaponKind::Frag,
        WeaponKind::Gatling,
        WeaponKind::Homing,
        WeaponKind::RcMissile,
        WeaponKind::DeathRay,
        WeaponKind::Mine,
    ];
    let human_slots: Vec<usize> = seats
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s.kind, SeatKind::HumanMouse | SeatKind::HumanKeyboard(_)))
        .map(|(i, _)| i)
        .collect();
    let targets: Vec<usize> = if human_slots.is_empty() {
        vec![0]
    } else {
        human_slots
    };
    match index {
        0..=7 => {
            let mut changed = false;
            for id in targets {
                changed |= battle.debug_set_weapon(id, WEAPONS[index]);
            }
            changed
        }
        8 => {
            let mut changed = false;
            for id in targets {
                changed |= battle.debug_set_weapon(id, WeaponKind::Bullet);
                changed |= battle.set_equipment(id, Some(EquipmentKind::ElToro));
            }
            changed
        }
        9 => {
            let mut changed = false;
            for id in targets {
                changed |= battle.set_equipment(id, Some(EquipmentKind::Shield));
            }
            changed
        }
        10 => battle.debug_spawn_crate(),
        _ => false,
    }
}

fn default_seats_for_launch(launch: &LaunchConfig) -> Vec<SeatSpec> {
    if launch.seat_specs.len() >= 2 {
        return launch.seat_specs.iter().take(MAX_TANKS).cloned().collect();
    }
    if let Some(n) = launch.arena_tanks {
        let mut seats = Vec::with_capacity(n);
        let mut cmd_idx = 0usize;
        for slot in 0..n {
            if slot == 0 && launch.human_p1 {
                seats.push(SeatSpec::new(
                    if launch.mouse_mode {
                        SeatKind::HumanMouse
                    } else {
                        SeatKind::HumanKeyboard(0)
                    },
                    None,
                ));
            } else if let Some(cmd) = launch.bot_cmds.get(cmd_idx) {
                cmd_idx += 1;
                seats.push(SeatSpec::new(SeatKind::CustomBot(cmd.clone()), None));
            } else {
                seats.push(SeatSpec::new(SeatKind::Laika, None));
            }
        }
        return seats;
    }
    match launch.mode {
        GameMode::LocalTwo => vec![
            SeatSpec::new(SeatKind::HumanKeyboard(0), None),
            SeatSpec::new(SeatKind::HumanKeyboard(1), None),
        ],
        GameMode::LocalThree => vec![
            SeatSpec::new(SeatKind::HumanKeyboard(0), None),
            SeatSpec::new(SeatKind::HumanKeyboard(1), None),
            SeatSpec::new(SeatKind::HumanKeyboard(2), None),
        ],
        GameMode::VersusLaika => vec![
            SeatSpec::new(SeatKind::HumanKeyboard(0), None),
            SeatSpec::new(SeatKind::Laika, None),
        ],
        GameMode::LaikaDuel => vec![
            SeatSpec::new(SeatKind::Laika, None),
            SeatSpec::new(SeatKind::Laika, None),
        ],
        GameMode::LaikaTriple => vec![SeatSpec::new(SeatKind::Laika, None); 3],
        GameMode::TeamThree => vec![
            SeatSpec::new(SeatKind::Laika, Some(1)),
            SeatSpec::new(SeatKind::Laika, Some(1)),
            SeatSpec::new(SeatKind::Laika, Some(1)),
            SeatSpec::new(SeatKind::Laika, Some(2)),
            SeatSpec::new(SeatKind::Laika, Some(2)),
            SeatSpec::new(SeatKind::Laika, Some(2)),
        ],
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn fullscreen_arena_size() -> (usize, usize) {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(context: *mut c_void) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
    }
    // 必须在创建窗口前开启 Per-Monitor V2 DPI 感知，以 1:1 物理像素渲染，避免 Windows DWM 缩放导致全屏模糊。
    let (w, h) = unsafe {
        SetProcessDpiAwarenessContext(-4_isize as *mut c_void);
        (GetSystemMetrics(0), GetSystemMetrics(1))
    };
    if w >= 640 && h >= 480 {
        (w as usize, h as usize)
    } else {
        (1280, 720)
    }
}

#[cfg(not(target_os = "windows"))]
fn fullscreen_arena_size() -> (usize, usize) {
    (1600, 900)
}

fn main() -> Result<(), Box<dyn Error>> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let default_seed = time.as_secs() ^ u64::from(time.subsec_nanos()).rotate_left(32);
    let launch = parse_launch_config(std::env::args());
    let mut match_seed = launch.seed.unwrap_or(default_seed);

    let net_cfg = build_net_config(&launch);
    if let (Some(cfg), Some(target_ticks)) = (net_cfg.as_ref(), launch.headless_net_ticks) {
        return run_headless_net(
            cfg.clone(),
            launch.bot_cmds.first().cloned(),
            launch.delay_ticks,
            target_ticks,
        );
    }

    let is_net = net_cfg.is_some();
    let replay_data = if is_net {
        None
    } else {
        launch
            .replay_path
            .as_ref()
            .map(|p| ArenaReplay::load_from_file(p))
            .transpose()?
    };
    let mut is_arena = is_net
        || replay_data.is_some()
        || launch.arena_tanks.is_some()
        || launch.seat_specs.len() >= 2;
    let mut active_seats = default_seats_for_launch(&launch);
    let initial_settings = ArenaSettingsSnapshot {
        pacing_idx: if launch.native_25hz {
            2
        } else if launch.fps_120hz || is_arena {
            1
        } else {
            0
        },
        skin_enabled: true,
        show_trails: false,
        muted: false,
        randomized: launch.is_3v3 && !is_arena,
        show_probes: false,
        arena_balanced: true,
        delay_ticks: launch.delay_ticks,
    };
    let mut unified_menu =
        UnifiedMenuState::new(active_seats.clone(), launch.bot_cmds.clone(), initial_settings);

    let is_3v3 = launch.is_3v3 && !is_arena;
    let wave_a0 = launch.wave_a0_opts();
    let mut theme_registry = ThemeRegistry::new(launch.theme.as_deref());
    let mut mode = launch.mode;
    let mut menu = MenuOverlayState::default();
    let mut replay_player: Option<ReplayPlayer> = None;
    let mut takeover_session: Option<TakeoverSession> = None;
    let (mut battle, mut bots, mut ext_bots, mut bot_names) = if is_net {
        let placeholder = Battle::new_random_round_with_options(
            2,
            BattleOptions::arena(2),
            Some(MazeOptions::for_arena(2)),
            match_seed,
        )?;
        (
            placeholder,
            vec![None, None],
            vec![None, None],
            Arc::from(["Waiting...".to_string(), "Lobby".to_string()]),
        )
    } else if let Some(rep) = replay_data {
        let names: Arc<[String]> = Arc::from(rep.bot_names.clone());
        let n = rep.tank_count;
        let (player, b) = ReplayPlayer::new(rep)?;
        replay_player = Some(player);
        (
            b,
            (0..n).map(|_| None).collect(),
            (0..n).map(|_| None).collect(),
            names,
        )
    } else if is_arena {
        rebuild_from_seats(&active_seats, unified_menu.settings, wave_a0, match_seed)?
    } else {
        let fixed_maze = is_3v3.then(|| large_maze_options(match_seed));
        let mut b = if wave_a0.has_overrides() {
            let mut opts = BattleOptions::default();
            opts.battle = menu.preferences().battle_settings();
            wave_a0.apply_to(&mut opts);
            let n = mode.participants().len();
            if is_3v3 {
                for slot in 0..n {
                    opts.teams[slot] = Some(if slot < 3 { 1 } else { 2 });
                }
            }
            Battle::new_random_round_with_options(n, opts, fixed_maze, match_seed)?
        } else {
            menu.preferences()
                .new_random_battle(mode, fixed_maze, match_seed)?
        };
        if launch.classic_ai_pool {
            b.set_enabled_specials(&[tank_core::WeaponKind::Laser]);
        }
        let lb = bots_for_game_mode(mode, menu.preferences().battle_settings());
        let n = b.tanks().len();
        (b, lb, (0..n).map(|_| None).collect(), Arc::from([]))
    };
    let mut mouse_mode = launch.mouse_mode;
    let mut world_threats = WorldThreats::default();
    let mut ping_board = TeamPingBoard::new();
    let mut camera = SpectatorCamera {
        show_labels: launch.show_labels || replay_player.is_some() || launch.net_spectate,
        ..SpectatorCamera::default()
    };
    if let Some(slot) = launch.follow_slot {
        camera.toggle_follow(slot.min(battle.tanks().len().saturating_sub(1)));
    }
    if let Some(z100) = launch.initial_zoom_x100 {
        camera.zoom = (z100 as f32 / 100.0).clamp(1.0, 3.0);
    }
    let follow_label_for = |cam: &SpectatorCamera, names: &[String]| -> String {
        match cam.follow_tank {
            Some(slot) => names
                .get(slot)
                .cloned()
                .unwrap_or_else(|| format!("跟随#{}", slot + 1)),
            None if cam.is_zoomed() => format!("{:.1}x", cam.zoom),
            None => "全图视角".to_string(),
        }
    };

    // Optional headless PNG / dynamic multi-frame sequence / render benchmark export
    if launch.render_png.is_some() || launch.render_seq_dir.is_some() || launch.bench_render {
        if let Some(ref dir) = launch.render_seq_dir {
            std::fs::create_dir_all(dir)?;
        }
        if launch.demo_weapons {
            let pool = [
                WeaponKind::Laser,
                WeaponKind::Frag,
                WeaponKind::Gatling,
                WeaponKind::Homing,
                WeaponKind::DeathRay,
                WeaponKind::Mine,
            ];
            for id in 0..battle.tanks().len() {
                battle.debug_set_weapon(id, pool[id % pool.len()]);
                if id % 2 == 0 {
                    battle.set_equipment(id, Some(EquipmentKind::Shield));
                }
            }
            battle.debug_spawn_crate();
            battle.debug_spawn_crate();
        }
        let mut frame = Frame::new()?;
        frame.set_theme(theme_registry.active().clone());
        if is_arena {
            frame.set_arena_mode(true);
            frame.set_show_trails(false);
        }
        if launch.super_overlay && (replay_player.is_some() || launch.net_spectate) {
            frame.set_super_overlay(true);
        }
        if launch.bench_render {
            frame.bench_stats = Some(crate::render::RenderBenchStats::default());
        }
        let mut snapshots = Snapshots::new(&battle);
        let kb_default = Keyboard::default();
        let out_sz = if is_arena { (1280, 720) } else { (WIDTH * 2, HEIGHT * 2) };
        let subframes = if launch.bench_render { 4usize } else { 1usize };
        let bench_start = Instant::now();
        let mut sim_elapsed = Duration::ZERO;
        let mut total_drawn = 0usize;

        if let (Some(player), Some(seek_to)) = (replay_player.as_mut(), launch.seek_frame) {
            let feed = player.seek(&mut battle, seek_to, &mut ping_board)?;
            snapshots = Snapshots::new(&battle);
            frame.set_kill_feed(feed);
            if is_arena {
                frame.set_camera(camera.clone());
                frame.set_active_pings(ping_board.all());
                frame.set_arena_hud(ArenaHudInfo {
                    bot_names: Arc::clone(&bot_names),
                    pacing_label: "120Hz",
                    show_trails: false,
                    mouse_mode,
                    replay_progress: Some((player.cursor(), player.total_ticks())),
                    follow_tank: camera.follow_tank,
                    replay_bar: Some(player.bar_state(follow_label_for(&camera, &bot_names))),
                    net_status: None,
                });
            }
            frame.draw_with_unified_menu(
                snapshots.frame(1.0),
                false,
                None,
                None,
                &unified_menu,
                kb_default.player_keys(),
                out_sz,
            )?;
            total_drawn += 1;
        } else {
            for step_idx in 0..launch.render_frames {
                let sim_t0 = launch.bench_render.then(Instant::now);
                let tank_count = battle.tanks().len();
                let step_hits = if let Some(player) = replay_player.as_mut() {
                    if let Some((_inputs, hits)) = player.step_forward(&mut battle, &mut ping_board)? {
                        hits
                    } else {
                        break;
                    }
                } else {
                    let mut v = vec![tank_core::TankInput::default(); tank_count];
                    if !battle.phase().frozen() {
                        let snap = snapshots.current();
                        ping_board.sync(snap.round_number(), snap.tick());
                        let active_pings = ping_board.all().to_vec();
                        let laika_count = bots.iter().filter(|b| b.is_some()).count();
                        let shared_world = if laika_count >= 2 {
                            world_threats.update(battle.maze(), snap);
                            Some(&world_threats)
                        } else {
                            None
                        };
                        for (slot, out) in v.iter_mut().enumerate().take(tank_count) {
                            if let Some(ext) = ext_bots.get_mut(slot).and_then(Option::as_mut) {
                                *out = ext.decide(snap);
                                if let Some(ping) = ext.take_pending_ping(snap) {
                                    ping_board.push(ping);
                                }
                            } else if let Some(ai) = bots.get_mut(slot).and_then(Option::as_mut) {
                                *out = ai.input_with_world_and_pings(
                                    battle.maze(),
                                    snap,
                                    shared_world,
                                    &active_pings,
                                );
                                if let Some(ping) = ai.pending_ping() {
                                    ping_board.push(ping);
                                }
                            }
                        }
                    }
                    battle.step(&v)?.hits
                };
                snapshots.advance(&battle);
                if let Some(t0) = sim_t0 {
                    sim_elapsed += t0.elapsed();
                }
                let tick = snapshots.current().tick();
                for hit in &step_hits {
                    frame.push_kill_event(Some(hit.owner), hit.victim, tick);
                }
                if is_arena {
                    ping_board.sync(snapshots.current().round_number(), tick);
                    frame.set_camera(camera.clone());
                    frame.set_active_pings(ping_board.all());
                    frame.set_arena_hud(ArenaHudInfo {
                        bot_names: Arc::clone(&bot_names),
                        pacing_label: "120Hz",
                        show_trails: false,
                        mouse_mode,
                        replay_progress: replay_player
                            .as_ref()
                            .map(|p| (p.cursor(), p.total_ticks())),
                        follow_tank: camera.follow_tank,
                        replay_bar: replay_player
                            .as_ref()
                            .map(|p| p.bar_state(follow_label_for(&camera, &bot_names))),
                        net_status: None,
                    });
                }
                for sub in 0..subframes {
                    let alpha = (sub + 1) as f64 / subframes as f64;
                    frame.draw_with_unified_menu(
                        snapshots.frame(alpha),
                        false,
                        None,
                        None,
                        &unified_menu,
                        kb_default.player_keys(),
                        out_sz,
                    )?;
                    total_drawn += 1;
                }
                if let Some(ref dir) = launch.render_seq_dir {
                    let tick_num = step_idx + 1;
                    if tick_num % launch.seq_step == 0 {
                        let seq_path = dir.join(format!("frame_{tick_num:04}.png"));
                        frame.save_png(&seq_path)?;
                    }
                }
            }
        }
        if launch.bench_render {
            let total_ms = bench_start.elapsed().as_secs_f64() * 1000.0;
            let sim_ms = sim_elapsed.as_secs_f64() * 1000.0;
            let render_ms = (total_ms - sim_ms).max(0.0);
            let ms_per_frame = render_ms / total_drawn.max(1) as f64;
            let fps = 1000.0 / ms_per_frame.max(1e-6);
            println!(
                "RenderBench {}x{} ({} ticks, {} frames @120Hz-sim): total={:.1}ms sim={:.1}ms render={:.1}ms ({:.2} ms/frame, {:.1} FPS)",
                out_sz.0, out_sz.1, launch.render_frames, total_drawn, total_ms, sim_ms, render_ms, ms_per_frame, fps
            );
            if let Some(st) = frame.bench_stats {
                let f = st.frames.max(1) as f64;
                let ms = |ns: u64| ns as f64 / 1e6 / f;
                println!(
                    "  breakdown (ms/f): vfx_upd={:.2} bg={:.2} g_clouds={:.2} spr+ray={:.2} shields={:.2} part+cl={:.2} proj+las={:.2} hud={:.2} menu={:.2} pack={:.2} | avg clouds={:.0} sparks={:.0} projs={:.0}",
                    ms(st.vfx_update_ns),
                    ms(st.bg_copy_ns),
                    ms(st.clouds_ns),
                    ms(st.sprites_ns),
                    ms(st.shields_ns),
                    ms(st.particles_other_ns),
                    ms(st.projectiles_ns),
                    ms(st.sidebars_ns),
                    ms(st.menu_ns),
                    ms(st.pack_ns),
                    st.cloud_count as f64 / f,
                    st.spark_count as f64 / f,
                    st.proj_count as f64 / f,
                );
            }
        }
        if let Some(tab) = launch.render_menu_tab {
            unified_menu.open = true;
            unified_menu.tab = tab;
            let kb = Keyboard::default();
            frame.draw_with_unified_menu(
                snapshots.frame(1.0),
                false,
                None,
                None,
                &unified_menu,
                kb.player_keys(),
                if is_arena { (1280, 720) } else { (WIDTH * 2, HEIGHT * 2) },
            )?;
        }
        if let Some(ref png_path) = launch.render_png {
            frame.save_png(png_path)?;
            println!("Saved headless render: {}", png_path.display());
        }
        if let Some(ref dir) = launch.render_seq_dir {
            println!("Saved headless sequence in: {}", dir.display());
        }
        return Ok(());
    }
    let mut async_bots = AsyncBotPool::new(ext_bots, 25);
    let mut pacing = if launch.native_25hz {
        RenderPacing::Native
    } else if launch.fps_120hz || is_arena {
        RenderPacing::Interpolated120
    } else {
        RenderPacing::default()
    };
    let mut rules = RoundRules::new(match_seed.rotate_left(1));
    if is_3v3 {
        rules.randomized = true;
        rules.start_round(&mut battle);
    }
    if launch.demo_weapons {
        let pool = [
            WeaponKind::Laser,
            WeaponKind::Frag,
            WeaponKind::Gatling,
            WeaponKind::Homing,
            WeaponKind::DeathRay,
            WeaponKind::Mine,
        ];
        for id in 0..battle.tanks().len() {
            battle.debug_set_weapon(id, pool[id % pool.len()]);
            if id % 2 == 0 {
                battle.set_equipment(id, Some(EquipmentKind::Shield));
            }
        }
        battle.debug_spawn_crate();
        battle.debug_spawn_crate();
    }
    let mut audio = audio::AudioEngine::new(std::path::Path::new("."));
    let (width, height) = if is_arena {
        fullscreen_arena_size()
    } else if is_3v3 {
        large_window_size()
    } else {
        initial_window_size()
    };
    let mut net_transport: Option<NetTransport> = None;
    let mut net_session: Option<NetSession> = None;
    let mut net_bridge_bot: Option<(u8, SubprocessBot)> = None;
    let net_bot_cmd: Option<String> = launch.bot_cmds.first().cloned();
    let net_start = Instant::now();
    let mut last_net_title = String::new();
    let mut last_net_human_input_at = Instant::now();
    if let Some(cfg) = net_cfg {
        net_transport = Some(NetTransport::connect(cfg.url.clone()));
        net_session = Some(NetSession::new(cfg));
    }

    let initial_title = net_session
        .as_ref()
        .map(NetSession::window_title)
        .unwrap_or_else(|| {
            window_title_with_theme(
                mode.label(),
                pacing,
                rules.randomized,
                audio.is_muted(),
                &theme_registry.active().name,
            )
        });
    if is_net {
        last_net_title = initial_title.clone();
    }
    let mut window = Window::new(
        &initial_title,
        width,
        height,
        WindowOptions {
            resize: !is_arena,
            borderless: is_arena,
            ..WindowOptions::default()
        },
    )?;
    #[cfg(target_os = "windows")]
    window_focus::install(&window)?;
    let set_win_bg = |win: &mut Window, rgb: u32| {
        win.set_background_color(
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
        );
    };
    set_win_bg(
        &mut window,
        if is_arena {
            theme_registry.active().arena_bg
        } else {
            theme_registry.active().page_bg
        },
    );
    window.set_target_fps(pacing.fps());
    let mut frame = Frame::new()?;
    frame.set_theme(theme_registry.active().clone());
    frame.set_show_team_pings(!launch.no_pings);
    if is_arena {
        frame.set_arena_mode(true);
        frame.set_show_trails(false);
    }
    let is_all_ai_arena = is_arena
        && !is_net
        && !active_seats
            .iter()
            .any(|s| matches!(s.kind, SeatKind::HumanMouse | SeatKind::HumanKeyboard(_)));
    if launch.super_overlay
        && (replay_player.is_some() || launch.net_spectate || is_all_ai_arena)
    {
        frame.set_super_overlay(true);
    }
    let keyboard = Rc::new(RefCell::new(Keyboard::default()));
    window.set_input_callback(Box::new(KeyEvents(Rc::clone(&keyboard))));
    let mut snapshots = Snapshots::new(&battle);
    if !is_net && replay_player.is_none() && async_bots.has_any() && !battle.phase().frozen() {
        async_bots.submit_tick(snapshots.current(), ping_board.all());
    }
    menu.start_match(mode, snapshots.current());
    let mut show_probes = false;
    let mut last_mouse_down = false;
    let mut scrubbing_timeline = false;
    let mut last_drag_pos: Option<(f32, f32)> = None;
    let mut last = Instant::now();
    let mut accumulated = Duration::ZERO;
    if let (Some(player), Some(seek_to)) = (replay_player.as_mut(), launch.seek_frame) {
        let feed = player.seek(&mut battle, seek_to, &mut ping_board)?;
        snapshots = Snapshots::new(&battle);
        frame.set_kill_feed(feed);
    }

    // Keep using buffer presentation while minimized so queued events still reach the callback.
    while window.is_open() {
        let now = Instant::now();
        let dt = now - last;
        let scaled_dt = if let Some(ref player) = replay_player {
            if player.is_paused() {
                Duration::ZERO
            } else {
                Duration::from_secs_f64((dt.as_secs_f64() * player.speed()).min(0.25))
            }
        } else {
            dt
        };
        accumulated = accumulated.saturating_add(scaled_dt).min(MAX_ACCUMULATED);
        last = now;
        let size = window.get_size();
        #[cfg(target_os = "windows")]
        let interrupted = window_focus::take_interruption();
        #[cfg(not(target_os = "windows"))]
        let interrupted = false;

        let mut start_new_mode: Option<GameMode> = None;
        let mut applied_prefs = false;

        if size.0 > 0 && size.1 > 0 {
            // 鼠标滚轮缩放 + 右键拖拽平移（仅 Arena / Replay 观战且菜单关闭时生效）
            if is_arena && !unified_menu.open {
                if let Some((_, scroll_y)) = window.get_scroll_wheel() {
                    if scroll_y.abs() > 0.01 {
                        camera.zoom_by(if scroll_y > 0.0 { 1.15 } else { 1.0 / 1.15 });
                    }
                }
                let has_mouse_human = replay_player.is_none()
                    && active_seats
                        .iter()
                        .any(|s| matches!(s.kind, SeatKind::HumanMouse));
                if !has_mouse_human && camera.is_zoomed() && window.get_mouse_down(MouseButton::Right)
                {
                    if let Some((mx, my)) = window.get_mouse_pos(MouseMode::Clamp) {
                        let pt = Frame::stage_point_for((mx, my), size, true);
                        let cur = (pt.x as f32, pt.y as f32);
                        if let Some((lx, ly)) = last_drag_pos {
                            camera.pan_by(cur.0 - lx, cur.1 - ly);
                        }
                        last_drag_pos = Some(cur);
                    }
                } else {
                    last_drag_pos = None;
                }
            } else {
                last_drag_pos = None;
            }

            let mouse_down = window.get_mouse_down(MouseButton::Left);
            if !mouse_down {
                scrubbing_timeline = false;
            } else if scrubbing_timeline && !unified_menu.open {
                if let (Some(player), Some((mx, my))) =
                    (replay_player.as_mut(), window.get_mouse_pos(MouseMode::Clamp))
                {
                    let pt = Frame::stage_point_for((mx, my), size, true);
                    if let Some(ratio) = replay_bar_timeline_ratio(pt.x as f32, pt.y as f32) {
                        let target = ((player.total_ticks() as f32) * ratio).round() as usize;
                        if target != player.cursor() {
                            let feed = player.seek(&mut battle, target, &mut ping_board)?;
                            snapshots = Snapshots::new(&battle);
                            frame.set_kill_feed(feed);
                            audio.reset();
                            accumulated = Duration::ZERO;
                        }
                    }
                }
            }
            if mouse_down && !last_mouse_down {
                if let Some((mx, my)) = window.get_mouse_pos(MouseMode::Clamp) {
                    let pt = Frame::stage_point_for((mx, my), size, is_arena);
                    let (sw, sh) = Frame::stage_dims(is_arena);
                    let mut quit_requested = false;
                    match unified_menu.click(pt.x as f32, pt.y as f32, sw, sh) {
                        UnifiedMenuAction::ApplySeatsAndStart => {
                            if is_net {
                                audio.play(audio::SoundEvent::UiClick);
                            } else {
                                audio.play(audio::SoundEvent::UiClick);
                                replay_player = None;
                                takeover_session = None;
                                frame.set_takeover_banner(None);
                                frame.set_super_overlay(false);
                                camera.reset();
                                match_seed = match_seed.wrapping_add(1);
                                active_seats = unified_menu.seats.clone();
                                is_arena = true;
                                let (b, lb, eb, names) = rebuild_from_seats(
                                    &active_seats,
                                    unified_menu.settings,
                                    wave_a0,
                                    match_seed,
                                )?;
                                battle = b;
                                bots = lb;
                                async_bots = AsyncBotPool::new(eb, 25);
                                bot_names = names;
                                if rules.randomized {
                                    rules.start_round(&mut battle);
                                }
                                frame.set_arena_mode(true);
                                frame.set_show_trails(unified_menu.settings.show_trails);
                                frame.clear_kill_feed();
                                snapshots = Snapshots::new(&battle);
                                if async_bots.has_any() && !battle.phase().frozen() {
                                    async_bots.submit_tick(snapshots.current(), ping_board.all());
                                }
                                audio.reset();
                                accumulated = Duration::ZERO;
                                keyboard.borrow_mut().reset();
                            }
                        }
                        UnifiedMenuAction::QuitGame => {
                            quit_requested = true;
                        }
                        UnifiedMenuAction::RestartRound => {
                            audio.play(audio::SoundEvent::UiClick);
                            if let Some(session) = net_session.as_mut() {
                                session.host_restart_round();
                            } else if let Some(player) = replay_player.as_mut() {
                                let feed = player.seek(&mut battle, 0, &mut ping_board)?;
                                snapshots = Snapshots::new(&battle);
                                frame.set_kill_feed(feed);
                            } else {
                                battle.restart_round()?;
                                async_bots.reset_round(battle.round_number());
                                if rules.randomized {
                                    rules.start_round(&mut battle);
                                }
                                for bot in bots.iter_mut().flatten() {
                                    bot.reset_loadout();
                                }
                                frame.clear_kill_feed();
                                snapshots.advance(&battle);
                                if async_bots.has_any() && !battle.phase().frozen() {
                                    async_bots.submit_tick(snapshots.current(), ping_board.all());
                                }
                            }
                            audio.reset();
                            accumulated = Duration::ZERO;
                            keyboard.borrow_mut().reset();
                        }
                        UnifiedMenuAction::UpdateSettings(s) => {
                            audio.play(audio::SoundEvent::UiClick);
                            pacing = match s.pacing_idx {
                                0 => RenderPacing::Interpolated,
                                1 => RenderPacing::Interpolated120,
                                _ => RenderPacing::Native,
                            };
                            window.set_target_fps(pacing.fps());
                            frame.set_skin_enabled(s.skin_enabled);
                            frame.set_show_trails(s.show_trails);
                            audio.set_muted(s.muted);
                            rules.randomized = s.randomized;
                            show_probes = s.show_probes;
                        }
                        UnifiedMenuAction::StartKeyCapture { .. } => {
                            audio.play(audio::SoundEvent::UiClick);
                            keyboard.borrow_mut().start_key_capture();
                        }
                        UnifiedMenuAction::ResetKeybinds => {
                            audio.play(audio::SoundEvent::UiClick);
                            keyboard.borrow_mut().reset_default_keys();
                        }
                        UnifiedMenuAction::Consumed => {
                            audio.play(audio::SoundEvent::UiClick);
                            if unified_menu.capturing.is_none() {
                                keyboard.borrow_mut().cancel_key_capture();
                            }
                        }
                        UnifiedMenuAction::None => {
                            if is_arena {
                                let mut handled = false;
                                if let Some(player) = replay_player.as_mut() {
                                    if let Some(act) = replay_bar_click(pt.x as f32, pt.y as f32) {
                                        handled = true;
                                        match act {
                                            ReplayBarAction::TogglePause => {
                                                if player.is_finished() {
                                                    let feed = player.seek(&mut battle, 0, &mut ping_board)?;
                                                    snapshots = Snapshots::new(&battle);
                                                    frame.set_kill_feed(feed);
                                                    player.set_paused(false);
                                                } else {
                                                    player.toggle_pause();
                                                }
                                            }
                                            ReplayBarAction::StepBack => {
                                                let feed = player.step_backward(&mut battle, &mut ping_board)?;
                                                snapshots = Snapshots::new(&battle);
                                                frame.set_kill_feed(feed);
                                                accumulated = Duration::ZERO;
                                            }
                                            ReplayBarAction::StepForward => {
                                                player.set_paused(true);
                                                if let Some((_inp, hits)) = player.step_forward(&mut battle, &mut ping_board)? {
                                                    let tk = battle.tick();
                                                    for hit in &hits {
                                                        frame.push_kill_event(Some(hit.owner), hit.victim, tk);
                                                    }
                                                    snapshots.advance(&battle);
                                                }
                                                accumulated = Duration::ZERO;
                                            }
                                            ReplayBarAction::CycleSpeed => {
                                                player.cycle_speed();
                                            }
                                            ReplayBarAction::CycleFollow => {
                                                camera.cycle_follow(snapshots.current());
                                            }
                                            ReplayBarAction::SeekRatio(ratio) => {
                                                scrubbing_timeline = true;
                                                let target = ((player.total_ticks() as f32) * ratio).round() as usize;
                                                let feed = player.seek(&mut battle, target, &mut ping_board)?;
                                                snapshots = Snapshots::new(&battle);
                                                frame.set_kill_feed(feed);
                                                audio.reset();
                                                accumulated = Duration::ZERO;
                                            }
                                        }
                                        audio.play(audio::SoundEvent::UiClick);
                                    }
                                }
                                if !handled {
                                    if let Some(slot) = left_sidebar_tank_click(
                                        pt.x as f32,
                                        pt.y as f32,
                                        snapshots.current().tanks().len(),
                                    ) {
                                        camera.toggle_follow(slot);
                                        audio.play(audio::SoundEvent::UiClick);
                                        handled = true;
                                    }
                                }
                                if !handled && replay_player.is_none() && !is_net {
                                    if let Some(item_idx) =
                                        right_sidebar_sandbox_click(pt.x as f32, pt.y as f32)
                                    {
                                        if apply_sandbox_item_index(&mut battle, &active_seats, item_idx)
                                        {
                                            snapshots.refresh_sandbox(&battle);
                                            audio.play(audio::SoundEvent::UiClick);
                                        }
                                    }
                                }
                            } else {
                                match menu.click(pt.x as f32, pt.y as f32) {
                                    MenuEvent::StartMatch(selected) => {
                                        audio.play(audio::SoundEvent::UiClick);
                                        start_new_mode = Some(selected);
                                    }
                                    MenuEvent::ApplySettings(_) => {
                                        audio.play(audio::SoundEvent::UiClick);
                                        applied_prefs = true;
                                    }
                                    MenuEvent::Consumed => {
                                        audio.play(audio::SoundEvent::UiClick);
                                    }
                                    MenuEvent::Ignored => {}
                                }
                            }
                        }
                    }
                    if quit_requested {
                        break;
                    }
                }
            }
            last_mouse_down = mouse_down;
        }

        frame.tick_toasts();
        if unified_menu.capturing.is_none() && window.is_key_pressed(Key::F6, KeyRepeat::No) {
            let next_theme = theme_registry.cycle_next().clone();
            set_win_bg(
                &mut window,
                if is_arena {
                    next_theme.arena_bg
                } else {
                    next_theme.page_bg
                },
            );
            let theme_name = next_theme.name.clone();
            frame.set_theme_with_toast(next_theme);
            if let Some(ref tk) = takeover_session {
                window.set_title(&format!("{} | 主题:{theme_name}", tk.banner_text()));
            } else if !is_net {
                window.set_title(&window_title_with_theme(
                    mode.label(),
                    pacing,
                    rules.randomized || menu.preferences().random_opening,
                    audio.is_muted(),
                    &theme_name,
                ));
            }
            audio.play(audio::SoundEvent::UiClick);
        }

        // 观战与回放快捷键（仅在 Arena/Replay 模式且菜单关闭时生效，不干扰经典 4399 键位）
        if is_arena && !unified_menu.open {
            if window.is_key_pressed(Key::L, KeyRepeat::No) {
                camera.show_labels = !camera.show_labels;
            }
            if takeover_session.is_some() && window.is_key_pressed(Key::Backspace, KeyRepeat::No) {
                if let Some(session) = takeover_session.take() {
                    let (player, feed, saved_names, saved_cam) =
                        session.restore_replay(&mut battle, &mut ping_board)?;
                    let n = battle.tanks().len();
                    replay_player = Some(player);
                    bots = (0..n).map(|_| None).collect();
                    async_bots = AsyncBotPool::empty();
                    bot_names = saved_names;
                    camera = saved_cam;
                    frame.set_kill_feed(feed);
                    frame.set_takeover_banner(None);
                    snapshots = Snapshots::new(&battle);
                    audio.reset();
                    accumulated = Duration::ZERO;
                    keyboard.borrow_mut().reset();
                    window.set_title(&window_title_with_theme(
                        mode.label(),
                        pacing,
                        rules.randomized,
                        audio.is_muted(),
                        &theme_registry.active().name,
                    ));
                    audio.play(audio::SoundEvent::UiClick);
                }
            } else if window.is_key_pressed(Key::Home, KeyRepeat::No)
                || window.is_key_pressed(Key::Backspace, KeyRepeat::No)
            {
                camera.reset();
            }
            if window.is_key_pressed(Key::Equal, KeyRepeat::Yes) {
                camera.zoom_by(1.12);
            }
            if window.is_key_pressed(Key::Minus, KeyRepeat::Yes) {
                camera.zoom_by(1.0 / 1.12);
            }
            if let Some(player) = replay_player.as_mut() {
                if window.is_key_pressed(Key::Space, KeyRepeat::No) {
                    if player.is_finished() {
                        let feed = player.seek(&mut battle, 0, &mut ping_board)?;
                        snapshots = Snapshots::new(&battle);
                        frame.set_kill_feed(feed);
                        player.set_paused(false);
                    } else {
                        player.toggle_pause();
                    }
                }
                if window.is_key_pressed(Key::LeftBracket, KeyRepeat::No) {
                    player.slower();
                }
                if window.is_key_pressed(Key::RightBracket, KeyRepeat::No) {
                    player.faster();
                }
                if window.is_key_pressed(Key::Period, KeyRepeat::Yes)
                    || window.is_key_pressed(Key::Right, KeyRepeat::Yes)
                {
                    player.set_paused(true);
                    if let Some((_inp, hits)) = player.step_forward(&mut battle, &mut ping_board)? {
                        let tk = battle.tick();
                        for hit in &hits {
                            frame.push_kill_event(Some(hit.owner), hit.victim, tk);
                        }
                        snapshots.advance(&battle);
                    }
                    accumulated = Duration::ZERO;
                }
                if window.is_key_pressed(Key::Comma, KeyRepeat::Yes)
                    || window.is_key_pressed(Key::Left, KeyRepeat::Yes)
                {
                    let feed = player.step_backward(&mut battle, &mut ping_board)?;
                    snapshots = Snapshots::new(&battle);
                    frame.set_kill_feed(feed);
                    accumulated = Duration::ZERO;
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
            if let Some((prof, act)) = unified_menu.capturing {
                if let Some(new_key) = keys.take_captured_key() {
                    keys.set_player_key(prof, act, new_key);
                    unified_menu.capturing = None;
                    audio.play(audio::SoundEvent::UiClick);
                }
            }
            let paused = menu.pauses_battle() || unified_menu.open;
            keys.set_menu_open(paused);
            let current_frozen = if is_net {
                snapshots.current().frozen()
            } else {
                battle.phase().frozen()
            };
            keys.set_round_frozen(current_frozen || paused);
            if !menu.pauses_battle() && unified_menu.capturing.is_none() && keys.take_press(Key::Escape) {
                unified_menu.toggle();
                audio.play(audio::SoundEvent::UiClick);
            }
            if !is_net && keys.take_press(Key::G) {
                if is_arena {
                    if !unified_menu.open && replay_player.is_some() {
                        if let Some(player) = replay_player.take() {
                            let (session, forked_battle, new_bots, new_seats, new_names) =
                                TakeoverSession::begin_takeover(
                                    player,
                                    &battle,
                                    camera.follow_tank,
                                    Arc::clone(&bot_names),
                                    camera.clone(),
                                )?;
                            battle = forked_battle;
                            bots = new_bots;
                            async_bots = AsyncBotPool::empty();
                            active_seats = new_seats;
                            bot_names = new_names;
                            camera.reset();
                            frame.set_super_overlay(false);
                            let banner = session.banner_text();
                            frame.set_takeover_banner(Some(banner.clone()));
                            window.set_title(&banner);
                            takeover_session = Some(session);
                            snapshots = Snapshots::new(&battle);
                            audio.reset();
                            accumulated = Duration::ZERO;
                            keys.reset();
                            audio.play(audio::SoundEvent::UiClick);
                        }
                    }
                } else {
                    let _ = menu.key(MenuKey::ToggleModes);
                    audio.play(audio::SoundEvent::UiClick);
                }
            }
            if !is_net && !is_arena && keys.take_press(Key::T) {
                match menu.key(MenuKey::ToggleSettings) {
                    MenuEvent::ApplySettings(_) => {
                        audio.play(audio::SoundEvent::UiClick);
                        applied_prefs = true;
                    }
                    _ => {
                        audio.play(audio::SoundEvent::UiClick);
                    }
                }
            } else if is_arena {
                let _ = keys.take_press(Key::T);
            }
            if menu.pauses_battle() {
                if keys.take_press(Key::Escape) {
                    let _ = menu.key(MenuKey::Escape);
                    audio.play(audio::SoundEvent::UiClick);
                }
                if keys.take_press(Key::Enter) {
                    match menu.key(MenuKey::Enter) {
                        MenuEvent::StartMatch(selected) => {
                            audio.play(audio::SoundEvent::UiClick);
                            start_new_mode = Some(selected);
                        }
                        MenuEvent::ApplySettings(_) => {
                            audio.play(audio::SoundEvent::UiClick);
                            applied_prefs = true;
                        }
                        _ => {}
                    }
                }
                for (num, key) in [
                    (1, Key::Key1),
                    (2, Key::Key2),
                    (3, Key::Key3),
                    (4, Key::Key4),
                ] {
                    if keys.take_press(key) {
                        if let MenuEvent::StartMatch(selected) = menu.key(MenuKey::ModeNumber(num))
                        {
                            audio.play(audio::SoundEvent::UiClick);
                            start_new_mode = Some(selected);
                        }
                    }
                }
                keys.clear_sandbox();
            }
            let is_all_ai_arena = is_arena
                && !is_net
                && takeover_session.is_none()
                && !active_seats
                    .iter()
                    .any(|s| matches!(s.kind, SeatKind::HumanMouse | SeatKind::HumanKeyboard(_)));
            let spectator_or_replay =
                replay_player.is_some() || launch.net_spectate || is_all_ai_arena;
            if !spectator_or_replay && frame.super_overlay() {
                frame.set_super_overlay(false);
            }
            if spectator_or_replay && is_arena && !unified_menu.open {
                if keys.take_press(Key::Tab) {
                    camera.cycle_follow(snapshots.current());
                }
                if keys.take_press(Key::P) {
                    frame.set_show_team_pings(!frame.show_team_pings());
                }
            } else if is_arena && !unified_menu.open && keys.take_press(Key::P) {
                frame.set_show_team_pings(!frame.show_team_pings());
            } else if keys.take_press(Key::P) | keys.take_press(Key::Tab) {
                show_probes = !show_probes;
            }
            if keys.take_toggle(Key::V) {
                if spectator_or_replay {
                    frame.set_super_overlay(!frame.super_overlay());
                } else {
                    frame.toggle_skin();
                }
            }
            if keys.take_toggle(Key::X) {
                frame.toggle_trails();
            }
            if keys.take_toggle(Key::Z) {
                mouse_mode = !mouse_mode;
            }
            let switch_mode = !is_net && keys.take_press(Key::N);
            if switch_mode {
                start_new_mode = Some(next_game_mode(mode));
            }
            let switch_pacing = keys.take_toggle(Key::F);
            if switch_pacing {
                pacing.toggle();
                window.set_target_fps(pacing.fps());
            }
            let switch_rules = !is_net && keys.take_toggle(Key::B);
            if switch_rules {
                rules.randomized = !rules.randomized;
            }
            let switch_mute = keys.take_toggle(Key::U);
            if switch_mute {
                audio.set_muted(!audio.is_muted());
            }
            if !is_net && applied_prefs {
                menu.preferences().apply_weapon_pool(&mut battle);
            }
            if let Some(new_mode) = start_new_mode {
                mode = new_mode;
                match_seed = match_seed.wrapping_add(1);
                battle = menu
                    .preferences()
                    .new_random_battle(mode, None, match_seed)?;
                if rules.randomized {
                    rules.start_round(&mut battle);
                }
                bots = bots_for_game_mode(mode, menu.preferences().battle_settings());
                async_bots = AsyncBotPool::empty();
                snapshots = Snapshots::new(&battle);
                menu.start_match(mode, snapshots.current());
                audio.reset();
                audio.play(audio::SoundEvent::UiClick);
                accumulated = Duration::ZERO;
                keys.reset();
                keys.set_menu_open(menu.pauses_battle());
                keys.set_round_frozen(battle.phase().frozen() || menu.pauses_battle());
                window.set_title(&window_title_with_theme(
                    mode.label(),
                    pacing,
                    rules.randomized || menu.preferences().random_opening,
                    audio.is_muted(),
                    &theme_registry.active().name,
                ));
            } else if !is_net && (switch_pacing || switch_rules || switch_mute || applied_prefs) {
                window.set_title(&window_title_with_theme(
                    mode.label(),
                    pacing,
                    rules.randomized || menu.preferences().random_opening,
                    audio.is_muted(),
                    &theme_registry.active().name,
                ));
            }
            if !is_net
                && start_new_mode.is_none()
                && !menu.pauses_battle()
                && !unified_menu.open
                && keys.take_press(Key::R)
            {
                if let Some(player) = replay_player.as_mut() {
                    let feed = player.seek(&mut battle, 0, &mut ping_board)?;
                    snapshots = Snapshots::new(&battle);
                    frame.set_kill_feed(feed);
                } else {
                    battle.restart_round()?;
                    async_bots.reset_round(battle.round_number());
                    if is_arena {
                        if rules.randomized {
                            rules.start_round(&mut battle);
                        }
                        for bot in bots.iter_mut().flatten() {
                            bot.reset_loadout();
                        }
                        frame.clear_kill_feed();
                    } else {
                        menu.preferences()
                            .configure_new_round(&mut battle, match_seed);
                        rules.start_round(&mut battle);
                        bots = bots_for_game_mode(mode, menu.preferences().battle_settings());
                    }
                    snapshots.advance(&battle);
                    if async_bots.has_any() && !battle.phase().frozen() {
                        async_bots.submit_tick(snapshots.current(), ping_board.all());
                    }
                    menu.observe_snapshot(snapshots.current());
                }
                audio.reset();
                accumulated = Duration::ZERO;
                keys.reset();
                keys.set_round_frozen(battle.phase().frozen());
            }
            if is_net {
                keys.clear_sandbox();
            } else if !menu.pauses_battle() && replay_player.is_none() {
                let sandbox_changed = if matches!(mode, GameMode::LaikaDuel | GameMode::LaikaTriple)
                {
                    let (loadout, crate_spawned) = keys.apply_duel_sandbox(&mut battle);
                    if loadout {
                        for bot in bots.iter_mut().flatten() {
                            bot.reset_loadout();
                        }
                    }
                    loadout || crate_spawned
                } else {
                    keys.apply_sandbox(&mut battle)
                };
                if sandbox_changed {
                    snapshots.refresh_sandbox(&battle);
                }
            }
        }

        if let (Some(transport), Some(session)) = (net_transport.as_ref(), net_session.as_mut()) {
            let now_ms = net_start.elapsed().as_millis() as u64;
            if !unified_menu.open && session.is_host {
                if !session.in_match {
                    if window.is_key_pressed(Key::Enter, KeyRepeat::No)
                        || window.is_key_pressed(Key::Space, KeyRepeat::No)
                    {
                        session.host_start_match(launch.seed);
                    }
                    if window.is_key_pressed(Key::B, KeyRepeat::No) {
                        session.host_add_laika(None);
                    }
                } else if window.is_key_pressed(Key::R, KeyRepeat::No) {
                    session.host_restart_round();
                }
            }

            let mut need_tick_decision = false;
            while let Some(ev) = transport.try_recv() {
                let need_audio =
                    audio.status() != audio::QueueStatus::Disabled && !audio.is_muted();
                let before_audio = (session.in_match && need_audio)
                    .then(|| snapshots.current().clone());
                let out = session.handle_event(ev, net_start.elapsed().as_millis() as u64);
                if out.lobby_updated && !session.in_match {
                    let occupied_names: Vec<String> = session
                        .seats
                        .iter()
                        .filter(|s| s.occupied)
                        .map(|s| s.name.clone())
                        .collect();
                    if !occupied_names.is_empty() {
                        bot_names = Arc::from(occupied_names);
                    }
                }
                if out.match_started {
                    if let Some(nb) = session.battle.as_ref() {
                        snapshots = Snapshots::new(nb);
                        bot_names = Arc::from(session.bot_names.clone());
                        frame.clear_kill_feed();
                        audio.reset();
                        accumulated = Duration::ZERO;
                        keyboard.borrow_mut().reset();
                        need_tick_decision = true;
                    }
                }
                if out.snapshot_restored {
                    if let Some(nb) = session.battle.as_ref() {
                        snapshots = Snapshots::new(nb);
                        bot_names = Arc::from(session.bot_names.clone());
                        accumulated = Duration::ZERO;
                        need_tick_decision = true;
                    }
                }
                if out.ticked {
                    if let Some(nb) = session.battle.as_ref() {
                        let kill_tick = nb.tick();
                        for hit in &out.hits {
                            frame.push_kill_event(Some(hit.owner), hit.victim, kill_tick);
                        }
                        if nb.round_number() != snapshots.current().round_number() {
                            frame.clear_kill_feed();
                            keyboard.borrow_mut().reset();
                        }
                        snapshots.advance(nb);
                        if frame.super_overlay() {
                            frame.decay_tank_thoughts();
                            let cur_snap = snapshots.current();
                            if cur_snap.tick().is_multiple_of(8) {
                                for tank in cur_snap.tanks().iter().filter(|t| t.alive) {
                                    if let Some(msg) = infer_tactical_thought(cur_snap, tank.id) {
                                        frame.push_tank_thought(tank.id, msg);
                                    }
                                }
                            }
                        }
                        if let Some(ref before) = before_audio {
                            audio::observe_battle_audio(
                                &mut audio,
                                before,
                                snapshots.current(),
                                &out.inputs,
                            );
                        }
                        accumulated = Duration::ZERO;
                        need_tick_decision = true;
                    }
                }
            }

            if session.in_match {
                match session.config.role {
                    SeatRole::BotBridge => {
                        if need_tick_decision {
                            step_net_bridge_bot(
                                session,
                                &mut net_bridge_bot,
                                net_bot_cmd.as_deref(),
                                launch.delay_ticks,
                            );
                        }
                    }
                    SeatRole::Human => {
                        if !unified_menu.open
                            && (need_tick_decision
                                || last_net_human_input_at.elapsed() >= TICK_DURATION)
                        {
                            last_net_human_input_at = Instant::now();
                            let human_input = if mouse_mode {
                                let snap = snapshots.current();
                                let mpos = (size.0 > 0 && size.1 > 0)
                                    .then(|| window.get_mouse_pos(MouseMode::Clamp))
                                    .flatten();
                                let m_left = window.get_mouse_down(MouseButton::Left);
                                let m_right = window.get_mouse_down(MouseButton::Right);
                                if let (Some(slot), Some(mp)) = (session.your_slot, mpos) {
                                    if let Some(t) =
                                        snap.tanks().get(usize::from(slot)).filter(|t| t.alive)
                                    {
                                        let target = Frame::world_point(snap, mp, size, true);
                                        let unit = snap.scale() / 50.0;
                                        mouse_to_tank_input(t.pose, target, unit, m_left, m_right)
                                    } else {
                                        TankInput::default()
                                    }
                                } else {
                                    TankInput::default()
                                }
                            } else {
                                let mut kb = keyboard.borrow_mut();
                                let p0 = kb.player_profile_tick(0);
                                let p1 = kb.player_profile_tick(1);
                                TankInput {
                                    forward: p0.forward || p1.forward,
                                    backward: p0.backward || p1.backward,
                                    left: p0.left || p1.left,
                                    right: p0.right || p1.right,
                                    fire: p0.fire || p1.fire,
                                }
                            };
                            session.queue_input(human_input, None);
                        }
                    }
                    SeatRole::ServerLaika | SeatRole::Spectator => {}
                }
            }

            session.maybe_send_ping(now_ms);
            session.flush_to(transport);
            let title = session.window_title();
            if title != last_net_title {
                window.set_title(&title);
                last_net_title = title;
            }
            accumulated = accumulated.min(TICK_DURATION);
        } else {
        if menu.pauses_battle() || unified_menu.open {
            accumulated = Duration::ZERO;
        }
        let replay_halted = replay_player
            .as_ref()
            .is_some_and(|p| p.is_paused() || p.is_finished());
        if replay_halted {
            accumulated = Duration::ZERO;
        }
        if replay_player.is_none() && async_bots.has_any() {
            let polled = async_bots.poll_results();
            for (_slot, ping) in polled.pings {
                ping_board.push(ping);
            }
            for (slot, thought) in polled.thoughts {
                frame.push_tank_thought(slot, thought);
            }
        }
        while accumulated >= TICK_DURATION
            && !menu.pauses_battle()
            && !unified_menu.open
            && !replay_halted
        {
            let tank_count = battle.tanks().len();
            let need_audio =
                audio.status() != audio::QueueStatus::Disabled && !audio.is_muted();
            let before_audio = need_audio.then(|| snapshots.current().clone());
            let (inputs, hits) = if let Some(player) = replay_player.as_mut() {
                if let Some((inp, hits)) = player.step_forward(&mut battle, &mut ping_board)? {
                    (inp, hits)
                } else {
                    accumulated = Duration::ZERO;
                    break;
                }
            } else {
                let mut v = if is_arena {
                    vec![tank_core::TankInput::default(); tank_count]
                } else {
                    keyboard.borrow_mut().next_tick_for(tank_count)
                };
                if !battle.phase().frozen() {
                    if async_bots.has_any() {
                        let polled = async_bots.poll_results();
                        for (_slot, ping) in polled.pings {
                            ping_board.push(ping);
                        }
                        for (slot, thought) in polled.thoughts {
                            frame.push_tank_thought(slot, thought);
                        }
                    }
                    let snap = snapshots.current();
                    ping_board.sync(snap.round_number(), snap.tick());
                    let active_pings = ping_board.all().to_vec();
                    if async_bots.has_any() {
                        async_bots.submit_tick(snap, &active_pings);
                    }
                    let mpos = if size.0 > 0 && size.1 > 0 {
                        window.get_mouse_pos(MouseMode::Clamp)
                    } else {
                        None
                    };
                    let m_left = window.get_mouse_down(MouseButton::Left);
                    let m_right = window.get_mouse_down(MouseButton::Right);
                    let laika_count = bots.iter().filter(|b| b.is_some()).count();
                    let shared_world = if laika_count >= 2 {
                        world_threats.update(battle.maze(), snap);
                        Some(&world_threats)
                    } else {
                        None
                    };
                    let mut kb = keyboard.borrow_mut();
                    for (slot, out) in v.iter_mut().enumerate().take(tank_count) {
                        if is_arena {
                            let is_takeover_slot = takeover_session
                                .as_ref()
                                .is_some_and(|tk| tk.controlled_slot == slot);
                            if is_takeover_slot {
                                if mouse_mode {
                                    if let (Some(t), Some(mp)) =
                                        (snap.tanks().get(slot).filter(|t| t.alive), mpos)
                                    {
                                        let target = Frame::world_point(snap, mp, size, is_arena);
                                        let unit = snap.scale() / 50.0;
                                        *out = mouse_to_tank_input(
                                            t.pose, target, unit, m_left, m_right,
                                        );
                                    }
                                } else {
                                    let p0 = kb.player_profile_tick(0);
                                    let p1 = kb.player_profile_tick(1);
                                    *out = TankInput {
                                        forward: p0.forward || p1.forward,
                                        backward: p0.backward || p1.backward,
                                        left: p0.left || p1.left,
                                        right: p0.right || p1.right,
                                        fire: p0.fire || p1.fire,
                                    };
                                }
                                continue;
                            }
                            match active_seats.get(slot).map(|s| &s.kind) {
                                Some(SeatKind::HumanMouse) => {
                                    if let (Some(t), Some(mp)) =
                                        (snap.tanks().get(slot).filter(|t| t.alive), mpos)
                                    {
                                        let target = Frame::world_point(snap, mp, size, is_arena);
                                        let unit = snap.scale() / 50.0;
                                        *out = mouse_to_tank_input(
                                            t.pose, target, unit, m_left, m_right,
                                        );
                                    }
                                }
                                Some(SeatKind::HumanKeyboard(profile)) => {
                                    *out = kb.player_profile_tick(*profile);
                                }
                                _ => {
                                    if async_bots.has_bot(slot) {
                                        *out = async_bots.latest_input(slot);
                                    } else if let Some(bot) =
                                        bots.get_mut(slot).and_then(Option::as_mut)
                                    {
                                        *out = bot.input_with_world_and_pings(
                                            battle.maze(),
                                            snap,
                                            shared_world,
                                            &active_pings,
                                        );
                                        if let Some(ping) = bot.pending_ping() {
                                            ping_board.push(ping);
                                        }
                                    }
                                }
                            }
                        } else {
                            if slot == 0
                                && mouse_mode
                                && bots.first().and_then(Option::as_ref).is_none()
                                && !async_bots.has_bot(0)
                            {
                                if let (Some(p1), Some(mp)) =
                                    (snap.tanks().first().filter(|t| t.alive), mpos)
                                {
                                    let target = Frame::world_point(snap, mp, size, is_arena);
                                    let unit = snap.scale() / 50.0;
                                    *out = mouse_to_tank_input(
                                        p1.pose, target, unit, m_left, m_right,
                                    );
                                }
                            }
                            if async_bots.has_bot(slot) {
                                *out = async_bots.latest_input(slot);
                            } else if let Some(bot) = bots.get_mut(slot).and_then(Option::as_mut) {
                                *out = bot.input_with_world_and_pings(
                                    battle.maze(),
                                    snap,
                                    shared_world,
                                    &active_pings,
                                );
                                if let Some(ping) = bot.pending_ping() {
                                    ping_board.push(ping);
                                }
                            }
                        }
                    }
                }
                let report = battle.step(&v)?;
                (v, report.hits)
            };
            let kill_tick = battle.tick();
            for hit in &hits {
                frame.push_kill_event(Some(hit.owner), hit.victim, kill_tick);
            }
            let mut keys = keyboard.borrow_mut();
            keys.set_round_frozen(battle.phase().frozen());
            if battle.round_number() != snapshots.current().round_number() {
                async_bots.reset_round(battle.round_number());
                if !is_arena {
                    menu.preferences()
                        .configure_new_round(&mut battle, match_seed);
                    rules.start_round(&mut battle);
                    bots = bots_for_game_mode(mode, menu.preferences().battle_settings());
                } else {
                    for bot in bots.iter_mut().flatten() {
                        bot.reset_loadout();
                    }
                    frame.clear_kill_feed();
                }
                keys.reset();
            } else {
                rules.spawn_crate_if_due(&mut battle);
            }
            snapshots.advance(&battle);
            if replay_player.is_none() && async_bots.has_any() && !battle.phase().frozen() {
                let next_snap = snapshots.current();
                ping_board.sync(next_snap.round_number(), next_snap.tick());
                async_bots.submit_tick(next_snap, ping_board.all());
            }
            frame.decay_tank_thoughts();
            if frame.super_overlay() {
                let cur_snap = snapshots.current();
                if cur_snap.tick().is_multiple_of(8) {
                    for tank in cur_snap.tanks().iter().filter(|t| t.alive) {
                        if !async_bots.has_bot(tank.id) {
                            if let Some(msg) = infer_tactical_thought(cur_snap, tank.id) {
                                frame.push_tank_thought(tank.id, msg);
                            }
                        }
                    }
                }
            }
            menu.observe_snapshot(snapshots.current());
            if let Some(ref before) = before_audio {
                audio::observe_battle_audio(&mut audio, before, snapshots.current(), &inputs);
            }
            accumulated -= TICK_DURATION;
        }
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
        let alpha = pacing.alpha(accumulated);
        let laika_status = if is_arena {
            None
        } else {
            bots.iter().flatten().next().map(LaikaBot::status)
        };
        if is_arena {
            if let Some(session) = net_session.as_mut() {
                session.ping_board.sync(
                    snapshots.current().round_number(),
                    snapshots.current().tick(),
                );
                frame.set_camera(camera.clone());
                frame.set_active_pings(session.ping_board.all());
                frame.set_arena_hud(ArenaHudInfo {
                    bot_names: Arc::clone(&bot_names),
                    pacing_label: pacing.label(),
                    show_trails: unified_menu.settings.show_trails,
                    mouse_mode,
                    replay_progress: None,
                    follow_tank: camera.follow_tank,
                    replay_bar: None,
                    net_status: Some(session.hud_compact_status()),
                });
            } else {
                ping_board.sync(
                    snapshots.current().round_number(),
                    snapshots.current().tick(),
                );
                frame.set_camera(camera.clone());
                frame.set_active_pings(ping_board.all());
                frame.set_arena_hud(ArenaHudInfo {
                    bot_names: Arc::clone(&bot_names),
                    pacing_label: pacing.label(),
                    show_trails: unified_menu.settings.show_trails,
                    mouse_mode,
                    replay_progress: replay_player
                        .as_ref()
                        .map(|p| (p.cursor(), p.total_ticks())),
                    follow_tank: camera.follow_tank,
                    replay_bar: replay_player
                        .as_ref()
                        .map(|p| p.bar_state(follow_label_for(&camera, &bot_names))),
                    net_status: None,
                });
            }
        }
        unified_menu.settings.skin_enabled = frame.skin_enabled();
        let kb_keys = *keyboard.borrow().player_keys();
        frame.draw_with_unified_menu(
            snapshots.frame(alpha),
            show_probes,
            laika_status,
            if is_arena { None } else { Some(&menu) },
            &unified_menu,
            &kb_keys,
            size,
        )?;
        window.update_with_buffer(frame.pixels(), size.0, size.1)?;
    }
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
        // 动态加载系统自带的 imm32.dll，兼容 Rust 自带 windows-gnu 工具链（无需静态链接 -limm32）。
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
        // minifb owns the live HWND on this thread. The callback stores no window pointer.
        let hwnd = window.get_window_handle();
        let installed = unsafe { SetWindowSubclass(hwnd, observe, 0, 0) };
        if installed == 0 {
            return Err(io::Error::other("无法监听窗口失焦和最小化消息"));
        }
        // 为当前游戏窗口禁用 Windows 中文输入法上下文，防止按 WASD 等方向键时弹出候选框（不影响其他软件）。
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
        assert_eq!(pacing.fps(), 60);
        assert_eq!(pacing.alpha(TICK_DURATION / 2), 0.5);
        assert_eq!(pacing.alpha(TICK_DURATION * 2), 1.0);
        pacing.toggle();
        assert_eq!(pacing.fps(), 120);
        assert_eq!(pacing.alpha(TICK_DURATION / 2), 0.5);
        assert!(window_title(Mode::LaikaDuel, pacing, false, false)
            .contains("[双Laika] [120Hz插值]"));
        pacing.toggle();
        assert_eq!(pacing.fps(), 25);
        assert_eq!(pacing.alpha(Duration::ZERO), 1.0);
        assert_eq!(pacing.alpha(TICK_DURATION / 2), 1.0);
        assert!(window_title(Mode::LaikaDuel, pacing, true, false)
            .contains("[双Laika] [25Hz原生] [随机道具乱斗]"));
        pacing.toggle();
        assert_eq!(pacing.fps(), 60);
        let cfg = parse_launch_config(["tank_debug_app", "--120hz"]);
        assert!(cfg.fps_120hz && !cfg.native_25hz);
    }

    #[test]
    fn f5_samples_all_starting_loadouts_and_adds_crates_on_logical_ticks() {
        let mut rules = RoundRules::new(42);
        let mut battle = Battle::new_random_round(2, BattleSettings::default(), None, 52).unwrap();
        rules.start_round(&mut battle);
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Bullet && tank.equipment().is_none()));
        assert!(battle.snapshot().crates().is_empty());

        rules.randomized = true;
        let mut weapons = Vec::new();
        let mut toro = false;
        let mut shield = false;
        let mut mixed = false;
        for _ in 0..64 {
            battle.restart_round().unwrap();
            rules.start_round(&mut battle);
            let tanks = battle.tanks();
            mixed |= tanks[0].weapon() != tanks[1].weapon()
                || tanks[0].equipment() != tanks[1].equipment();
            for tank in tanks {
                match tank.equipment() {
                    Some(EquipmentKind::ElToro) => {
                        assert_eq!(tank.weapon(), WeaponKind::Bullet);
                        toro = true;
                    }
                    equipment => {
                        assert_ne!(tank.weapon(), WeaponKind::Bullet);
                        weapons.push(tank.weapon());
                        shield |= equipment == Some(EquipmentKind::Shield);
                    }
                }
            }
        }
        assert!(toro && shield && mixed);
        assert!(WeaponKind::IMPLEMENTED_SPECIALS
            .iter()
            .all(|weapon| weapons.contains(weapon)));
        assert_eq!(battle.snapshot().crates().len(), 1);
        for tick in 1..=EXTRA_CRATE_INTERVAL {
            battle.step(&[Default::default(); 2]).unwrap();
            rules.spawn_crate_if_due(&mut battle);
            assert_eq!(
                battle.snapshot().crates().len(),
                1 + usize::from(tick == EXTRA_CRATE_INTERVAL)
            );
        }
        rules.randomized = false;
        battle.restart_round().unwrap();
        rules.start_round(&mut battle);
        assert!(battle.snapshot().crates().is_empty());
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Bullet && tank.equipment().is_none()));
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
        assert!(cfg.native_25hz);
        assert_eq!(cfg.seed, Some(42));
        assert!(cfg.classic_ai_pool);
        assert!(!cfg.is_3v3);
    }

    #[test]
    fn net_client_cli_connect_flags_parse_correctly() {
        let cfg = parse_launch_config([
            "tank_debug_app",
            "--connect",
            "ws://127.0.0.1:18080",
            "--room",
            "arena1",
            "--name",
            "Striker",
            "--net-team",
            "2",
            "--host-start",
            "--add-laika",
            "3",
            "--headless-net",
            "150",
            "--bot",
            "python bot.py",
        ]);
        assert_eq!(cfg.connect_url.as_deref(), Some("ws://127.0.0.1:18080"));
        assert_eq!(cfg.net_room, "arena1");
        assert_eq!(cfg.net_name.as_deref(), Some("Striker"));
        assert_eq!(cfg.net_team, Some(2));
        assert!(cfg.host_auto_start);
        assert_eq!(cfg.add_laika_count, 3);
        assert_eq!(cfg.headless_net_ticks, Some(150));
        let net = build_net_config(&cfg).unwrap();
        assert_eq!(net.role, SeatRole::BotBridge);
        assert_eq!(net.player_name, "Striker");
        assert_eq!(net.preferred_team, Some(2));

        let spectate_cfg = parse_launch_config([
            "tank_debug_app",
            "--connect=ws://127.0.0.1:18080",
            "--spectate",
            "--headless-net=0",
        ]);
        assert_eq!(spectate_cfg.net_room, "lobby");
        assert_eq!(spectate_cfg.headless_net_ticks, Some(0));
        let spectate_net = build_net_config(&spectate_cfg).unwrap();
        assert_eq!(spectate_net.role, SeatRole::Spectator);
        assert_eq!(spectate_net.player_name, "Player");

        let default_bot_cfg = parse_launch_config([
            "tank_debug_app",
            "--connect",
            "ws://localhost:18080",
            "--bot",
            "python my_bot.py",
        ]);
        let bot_net = build_net_config(&default_bot_cfg).unwrap();
        assert_eq!(bot_net.role, SeatRole::BotBridge);
        assert_eq!(bot_net.player_name, "Bot");
    }

    #[test]
    fn wave_a0_and_theme_cli_flags_parse_correctly() {
        let cfg = parse_launch_config([
            "tank_debug_app",
            "--arena=6",
            "--lives",
            "3",
            "--symmetry",
            "mirrorx",
            "--airdrop",
            "--storm",
            "250",
            "--mine-limit",
            "4",
            "--mine-ttl=300",
            "--theme",
            "neon_cyber",
            "--super-overlay",
        ]);
        assert_eq!(cfg.arena_tanks, Some(6));
        assert_eq!(cfg.lives, 3);
        assert_eq!(cfg.symmetry, MazeSymmetry::MirrorX);
        assert!(cfg.airdrop);
        assert_eq!(cfg.storm_start_tick, Some(250));
        assert_eq!(cfg.mine_limit, Some(4));
        assert_eq!(cfg.mine_ttl, Some(300));
        assert_eq!(cfg.theme.as_deref(), Some("neon_cyber"));
        assert!(cfg.super_overlay);

        let mut opts = BattleOptions::arena(6);
        cfg.wave_a0_opts().apply_to(&mut opts);
        assert_eq!(opts.lives_per_tank, 3);
        assert_eq!(opts.symmetry, MazeSymmetry::MirrorX);
        assert!(opts.airdrop_enabled);
        assert_eq!(opts.storm_start_tick, Some(250));
        assert_eq!(opts.mine_limit_per_tank, Some(4));
        assert_eq!(opts.mine_ttl_ticks, Some(300));

        let sym2 = parse_launch_config(["tank_debug_app", "--symmetry=point180", "--lives=9"]);
        assert_eq!(sym2.symmetry, MazeSymmetry::Point180);
        assert_eq!(sym2.lives, 5);
    }
}
