//! 桌面试驾的窗口、按键与固定步长驱动。

#![deny(unsafe_code)]

mod render;

use std::error::Error;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use minifb::{Key, KeyRepeat, Window, WindowOptions};
use tank_ai::LaikaBot;
use tank_core::config::TICK_DURATION;
use tank_core::{Battle, BattleSettings, TankInput};

use crate::render::{Frame, HEIGHT, WIDTH};

const PLAYER_KEYS: [[Key; 5]; 2] = [
    [Key::W, Key::S, Key::A, Key::D, Key::Space],
    [Key::Up, Key::Down, Key::Left, Key::Right, Key::M],
];

fn main() -> Result<(), Box<dyn Error>> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let seed = time.as_secs() ^ u64::from(time.subsec_nanos()).rotate_left(32);
    let settings = BattleSettings::default();
    let mut battle = Battle::new_random_round(2, settings, None, seed)?;
    let mut laika = None;
    let (width, height) = initial_window_size();
    let mut window = Window::new(
        "坦克迷宫调试台",
        width,
        height,
        WindowOptions {
            resize: true,
            ..WindowOptions::default()
        },
    )?;
    window.set_target_fps(60);
    let mut frame = Frame::new()?;
    let mut snapshot = battle.snapshot();
    let mut show_probes = false;
    let mut dirty = true;
    let mut fire_buffer = [false; 2];
    let mut last = Instant::now();
    let mut accumulated = Duration::ZERO;

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let now = Instant::now();
        // 窗口长时间暂停后限制补帧。每次模拟调用始终是完整的 40 ms。
        accumulated += (now - last).min(TICK_DURATION * 5);
        last = now;

        if window.is_key_pressed(Key::F1, KeyRepeat::No)
            || window.is_key_pressed(Key::Tab, KeyRepeat::No)
        {
            show_probes = !show_probes;
            dirty = true;
        }
        let switch_mode = window.is_key_pressed(Key::F2, KeyRepeat::No);
        if switch_mode {
            laika = if laika.is_some() {
                None
            } else {
                Some(LaikaBot::new(1, settings))
            };
        }
        if switch_mode || window.is_key_pressed(Key::R, KeyRepeat::No) {
            battle.restart_round()?;
            snapshot = battle.snapshot();
            dirty = true;
            accumulated = Duration::ZERO;
            fire_buffer = [false; 2];
        }
        fire_buffer[0] |= window.is_key_pressed(Key::Space, KeyRepeat::No)
            || window.is_key_pressed(Key::Q, KeyRepeat::No);
        fire_buffer[1] |= window.is_key_pressed(Key::M, KeyRepeat::No);

        let mut stepped = false;
        while accumulated >= TICK_DURATION {
            let inputs = PLAYER_KEYS.map(|[forward, backward, left, right, fire]| TankInput {
                forward: window.is_key_down(forward),
                backward: window.is_key_down(backward),
                left: window.is_key_down(left),
                right: window.is_key_down(right),
                fire: window.is_key_down(fire),
            });
            let [mut p1, mut p2] = inputs;
            p1.fire |= window.is_key_down(Key::Q) || fire_buffer[0];
            if let Some(bot) = &mut laika {
                p2 = bot.input(battle.maze(), &snapshot);
            } else {
                p2.fire |= fire_buffer[1];
            }
            battle.step(&[p1, p2])?;
            snapshot = battle.snapshot();
            fire_buffer = [false; 2];
            accumulated -= TICK_DURATION;
            stepped = true;
        }
        if stepped {
            dirty = true;
        }

        let size = window.get_size();
        if size.0 == 0 || size.1 == 0 {
            window.update();
            continue;
        }
        if dirty || frame.size() != size {
            frame.draw(
                &snapshot,
                show_probes,
                laika.as_ref().map(LaikaBot::status),
                size,
            )?;
            dirty = false;
        }
        window.update_with_buffer(frame.pixels(), size.0, size.1)?;
    }
    Ok(())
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
        .min(f64::from(screen_height) * 0.90 / HEIGHT as f64)
        .max(1.0);
    (
        (WIDTH as f64 * scale).round() as usize,
        (HEIGHT as f64 * scale).round() as usize,
    )
}

#[cfg(not(target_os = "windows"))]
fn initial_window_size() -> (usize, usize) {
    (WIDTH * 2, HEIGHT * 2)
}
