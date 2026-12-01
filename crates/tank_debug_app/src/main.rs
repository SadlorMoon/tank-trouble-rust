//! 桌面试驾的窗口、按键与固定步长驱动。

#![deny(unsafe_code)]

mod assets;
mod input;
mod interpolate;
mod render;

use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use minifb::{Key, Window, WindowOptions};
use tank_ai::LaikaBot;
use tank_core::config::TICK_DURATION;
use tank_core::{Battle, BattleSettings};

use crate::input::{KeyEvents, Keyboard};
use crate::interpolate::Snapshots;
use crate::render::{Frame, HEIGHT, WIDTH};

const MAX_ACCUMULATED: Duration = Duration::from_millis(5 * tank_core::config::TICK_MILLIS);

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
    window.set_background_color(255, 255, 255);
    window.set_target_fps(60);
    let mut frame = Frame::new()?;
    let keyboard = Rc::new(RefCell::new(Keyboard::default()));
    window.set_input_callback(Box::new(KeyEvents(Rc::clone(&keyboard))));
    let mut snapshots = Snapshots::new(&battle);
    let mut show_probes = false;
    let mut last = Instant::now();
    let mut accumulated = Duration::ZERO;

    // Keep using buffer presentation while minimized so queued events still reach the callback.
    while window.is_open() {
        let now = Instant::now();
        accumulated = accumulated.saturating_add(now - last).min(MAX_ACCUMULATED);
        last = now;

        {
            let mut keys = keyboard.borrow_mut();
            if keys.take_press(Key::Escape) {
                break;
            }
            if !window.is_active() {
                *keys = Keyboard::default();
            }
            if keys.take_press(Key::F1) | keys.take_press(Key::Tab) {
                show_probes = !show_probes;
            }
            if keys.take_press(Key::F3) {
                frame.toggle_skin();
            }
            let switch_mode = keys.take_press(Key::F2);
            if switch_mode {
                laika = if laika.is_some() {
                    None
                } else {
                    Some(LaikaBot::new(1, settings))
                };
            }
            if switch_mode | keys.take_press(Key::R) {
                battle.restart_round()?;
                snapshots.advance(&battle);
                accumulated = Duration::ZERO;
                keys.clear_presses();
            }
            if keys.apply_sandbox(&mut battle) {
                snapshots.refresh_sandbox(&battle);
            }
        }

        while accumulated >= TICK_DURATION {
            let mut inputs = keyboard.borrow_mut().next_tick();
            if let Some(bot) = &mut laika {
                inputs[1] = bot.input(battle.maze(), snapshots.current());
            }
            battle.step(&inputs)?;
            snapshots.advance(&battle);
            accumulated -= TICK_DURATION;
        }

        let size = window.get_size();
        if size.0 == 0 || size.1 == 0 {
            let (width, height) = frame.size();
            if width == 0 {
                window.update_with_buffer(&[0xFFFFFF], 1, 1)?;
            } else {
                window.update_with_buffer(frame.pixels(), width, height)?;
            }
            continue;
        }
        let alpha = accumulated.div_duration_f64(TICK_DURATION);
        frame.draw(
            snapshots.frame(alpha),
            show_probes,
            laika.as_ref().map(LaikaBot::status),
            size,
        )?;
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
