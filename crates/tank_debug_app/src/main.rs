//! 桌面试驾的窗口、按键与固定步长驱动。

#![deny(unsafe_code)]

mod assets;
mod audio;
mod input;
mod interpolate;
mod menus;
mod render;

use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use minifb::{Key, MouseButton, MouseMode, Window, WindowOptions};
use tank_ai::LaikaBot;
use tank_core::config::{TICK_DURATION, TICK_HZ};
use tank_core::{
    Battle, BattleSettings, EquipmentKind, GameRng, MazeOptions, SplitMix64, WeaponKind,
};

use crate::input::{KeyEvents, Keyboard};
use crate::interpolate::Snapshots;
use crate::menus::{GameMode, MenuEvent, MenuKey, MenuOverlayState};
use crate::render::{Frame, HEIGHT, WIDTH};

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

fn window_title_text(
    mode_label: &str,
    pacing: RenderPacing,
    randomized: bool,
    muted: bool,
) -> String {
    let round = if randomized {
        "随机道具乱斗"
    } else {
        "标准开局"
    };
    let sound = if muted { "静音" } else { "音效开" };
    format!(
        "坦克对战 [{mode_label}] [{}] [{round}] [{sound}] | P/Tab探针 N切模式 V皮肤 F帧率 B乱斗 U静音 G菜单 T设置 R重开",
        pacing.label()
    )
}

#[cfg(test)]
fn window_title(mode: Mode, pacing: RenderPacing, randomized: bool, muted: bool) -> String {
    window_title_text(mode.label(), pacing, randomized, muted)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LaunchConfig {
    mode: GameMode,
    seed: Option<u64>,
    native_25hz: bool,
    fps_120hz: bool,
    classic_ai_pool: bool,
    is_3v3: bool,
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
        }
    }
    cfg
}

fn main() -> Result<(), Box<dyn Error>> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let default_seed = time.as_secs() ^ u64::from(time.subsec_nanos()).rotate_left(32);
    let launch = parse_launch_config(std::env::args());
    let mut match_seed = launch.seed.unwrap_or(default_seed);
    let is_3v3 = launch.is_3v3;
    let mut mode = launch.mode;
    let mut menu = MenuOverlayState::default();
    let fixed_maze = is_3v3.then(|| large_maze_options(match_seed));
    let mut battle = menu
        .preferences()
        .new_random_battle(mode, fixed_maze, match_seed)?;
    if launch.classic_ai_pool {
        battle.set_enabled_specials(&[tank_core::WeaponKind::Laser]);
    }
    let mut bots = bots_for_game_mode(mode, menu.preferences().battle_settings());
    let mut pacing = if launch.native_25hz {
        RenderPacing::Native
    } else if launch.fps_120hz {
        RenderPacing::Interpolated120
    } else {
        RenderPacing::default()
    };
    let mut rules = RoundRules::new(match_seed.rotate_left(1));
    if is_3v3 {
        rules.randomized = true;
        rules.start_round(&mut battle);
    }
    let mut audio = audio::AudioEngine::new(std::path::Path::new("."));
    let (width, height) = if is_3v3 {
        large_window_size()
    } else {
        initial_window_size()
    };
    let mut window = Window::new(
        &window_title_text(mode.label(), pacing, rules.randomized, audio.is_muted()),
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
    menu.start_match(mode, snapshots.current());
    let mut show_probes = false;
    let mut last_mouse_down = false;
    let mut last = Instant::now();
    let mut accumulated = Duration::ZERO;

    // Keep using buffer presentation while minimized so queued events still reach the callback.
    while window.is_open() {
        let now = Instant::now();
        accumulated = accumulated.saturating_add(now - last).min(MAX_ACCUMULATED);
        last = now;
        let size = window.get_size();
        #[cfg(target_os = "windows")]
        let interrupted = window_focus::take_interruption();
        #[cfg(not(target_os = "windows"))]
        let interrupted = false;

        let mut start_new_mode: Option<GameMode> = None;
        let mut applied_prefs = false;

        if size.0 > 0 && size.1 > 0 {
            let mouse_down = window.get_mouse_down(MouseButton::Left);
            if mouse_down && !last_mouse_down {
                if let Some((mx, my)) = window.get_mouse_pos(MouseMode::Clamp) {
                    let pt = Frame::stage_point((mx, my), size);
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
            last_mouse_down = mouse_down;
        }

        {
            let mut keys = keyboard.borrow_mut();
            keys.set_window_active(
                window.is_active() && size.0 != 0 && size.1 != 0,
                interrupted,
                held_keys,
            );
            keys.set_menu_open(menu.pauses_battle());
            keys.set_round_frozen(battle.phase().frozen() || menu.pauses_battle());
            if keys.take_press(Key::G) {
                let _ = menu.key(MenuKey::ToggleModes);
                audio.play(audio::SoundEvent::UiClick);
            }
            if keys.take_press(Key::T) {
                match menu.key(MenuKey::ToggleSettings) {
                    MenuEvent::ApplySettings(_) => {
                        audio.play(audio::SoundEvent::UiClick);
                        applied_prefs = true;
                    }
                    _ => {
                        audio.play(audio::SoundEvent::UiClick);
                    }
                }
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
            } else if keys.take_press(Key::Escape) {
                break;
            }
            if keys.take_press(Key::P) | keys.take_press(Key::Tab) {
                show_probes = !show_probes;
            }
            if keys.take_toggle(Key::V) {
                frame.toggle_skin();
            }
            let switch_mode = keys.take_press(Key::N);
            if switch_mode {
                start_new_mode = Some(next_game_mode(mode));
            }
            let switch_pacing = keys.take_toggle(Key::F);
            if switch_pacing {
                pacing.toggle();
                window.set_target_fps(pacing.fps());
            }
            let switch_rules = keys.take_toggle(Key::B);
            if switch_rules {
                rules.randomized = !rules.randomized;
            }
            let switch_mute = keys.take_toggle(Key::U);
            if switch_mute {
                audio.set_muted(!audio.is_muted());
            }
            if applied_prefs {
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
                snapshots = Snapshots::new(&battle);
                menu.start_match(mode, snapshots.current());
                audio.reset();
                audio.play(audio::SoundEvent::UiClick);
                accumulated = Duration::ZERO;
                keys.reset();
                keys.set_menu_open(menu.pauses_battle());
                keys.set_round_frozen(battle.phase().frozen() || menu.pauses_battle());
                window.set_title(&window_title_text(
                    mode.label(),
                    pacing,
                    rules.randomized || menu.preferences().random_opening,
                    audio.is_muted(),
                ));
            } else if switch_pacing || switch_rules || switch_mute || applied_prefs {
                window.set_title(&window_title_text(
                    mode.label(),
                    pacing,
                    rules.randomized || menu.preferences().random_opening,
                    audio.is_muted(),
                ));
            }
            if start_new_mode.is_none() && !menu.pauses_battle() && keys.take_press(Key::R) {
                battle.restart_round()?;
                menu.preferences()
                    .configure_new_round(&mut battle, match_seed);
                rules.start_round(&mut battle);
                bots = bots_for_game_mode(mode, menu.preferences().battle_settings());
                snapshots.advance(&battle);
                menu.observe_snapshot(snapshots.current());
                audio.reset();
                accumulated = Duration::ZERO;
                keys.reset();
                keys.set_round_frozen(battle.phase().frozen());
            }
            if !menu.pauses_battle() {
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

        if menu.pauses_battle() {
            accumulated = Duration::ZERO;
        }
        while accumulated >= TICK_DURATION && !menu.pauses_battle() {
            let tank_count = battle.tanks().len();
            let mut inputs = keyboard.borrow_mut().next_tick_for(tank_count);
            if !battle.phase().frozen() {
                for (input, bot) in inputs.iter_mut().zip(&mut bots) {
                    if let Some(bot) = bot {
                        *input = bot.input(battle.maze(), snapshots.current());
                    }
                }
            }
            let before_audio = snapshots.current().clone();
            battle.step(&inputs)?;
            let mut keys = keyboard.borrow_mut();
            keys.set_round_frozen(battle.phase().frozen());
            if battle.round_number() != snapshots.current().round_number() {
                menu.preferences()
                    .configure_new_round(&mut battle, match_seed);
                rules.start_round(&mut battle);
                bots = bots_for_game_mode(mode, menu.preferences().battle_settings());
                keys.reset();
            } else {
                rules.spawn_crate_if_due(&mut battle);
            }
            snapshots.advance(&battle);
            menu.observe_snapshot(snapshots.current());
            audio::observe_battle_audio(&mut audio, &before_audio, snapshots.current(), &inputs);
            accumulated -= TICK_DURATION;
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
        let laika_status = bots.iter().flatten().next().map(LaikaBot::status);
        frame.draw_with_menu(
            snapshots.frame(alpha),
            show_probes,
            laika_status,
            Some(&menu),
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
}
