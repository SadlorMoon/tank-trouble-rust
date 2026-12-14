//! Offline draw-cost count for a busy 8-player game in the side-card layout.
//!
//! Runs a real local game (8 seats, large maze, brawl crates, Laika bots that post
//! thoughts) through `ClientApp::render_frame` with a painter that draws nothing and only
//! counts what the browser's Canvas 2D would be asked to do: draw calls, picture draws,
//! text draws, cached layer rebuilds and new textures. Timing is left to the caller
//! (`tools/benchmarks/draw_cost.py` times whole runs), so this file needs no clock.
//!
//! Usage:
//!   draw_cost [--frames N] [--width W] [--height H] [--portraits none|still|animated]
//!             [--repick-every N]
//!
//! `--repick-every N` picks new pictures for every seat each N frames, the way joining
//! rooms and opening replays changes them, to check that old textures are freed.
//! Prints one JSON object with per-frame averages and maxima, and what is still held at
//! the end: textures and their bytes in the painter, and pixel bytes kept by the client.

use std::collections::HashMap;

use tank_client::painter::{
    Affine2d, BitmapRgba, GradientStop, LayerKey, PathCmd, Painter, Rgba, SpriteId, StrokeStyle,
    TextStyle, Viewport,
};
use tank_client::portraits::{encode_animated_portrait, PortraitKey, PORTRAIT_H, PORTRAIT_W};
use tank_client::ui::ClientApp;
use tank_client::{DuelPreset, MatchSetup, SlotRole};

#[derive(Default)]
struct Counts {
    draw_calls: u64,
    sprite_draws: u64,
    text_draws: u64,
    layer_builds: u64,
    new_textures: u64,
    texture_bytes: u64,
}

#[derive(Default)]
struct CountingPainter {
    sprites: HashMap<SpriteId, u64>,
    layers: std::collections::HashMap<u8, LayerKey>,
    now: Counts,
    width: u32,
    height: u32,
}

impl CountingPainter {
    fn call(&mut self) {
        self.now.draw_calls += 1;
    }
}

impl Painter for CountingPainter {
    fn size_px(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn clear(&mut self, _c: Rgba) {
        self.call();
    }
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn set_transform(&mut self, _xf: Affine2d) {}
    fn clip_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32) {}
    fn fill_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32, _c: Rgba) {
        self.call();
    }
    fn stroke_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32, _c: Rgba, _s: StrokeStyle) {
        self.call();
    }
    fn fill_rounded_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32, _r: f32, _c: Rgba) {
        self.call();
    }
    fn stroke_rounded_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32, _r: f32, _c: Rgba, _s: StrokeStyle) {
        self.call();
    }
    fn fill_circle(&mut self, _cx: f32, _cy: f32, _r: f32, _c: Rgba) {
        self.call();
    }
    fn fill_circle_linear_gradient(&mut self, _cx: f32, _cy: f32, _r: f32, _x0: f32, _y0: f32, _x1: f32, _y1: f32, _s: &[GradientStop]) {
        self.call();
    }
    fn fill_circle_radial_gradient(&mut self, _cx: f32, _cy: f32, _r: f32, _gx: f32, _gy: f32, _gr: f32, _s: &[GradientStop]) {
        self.call();
    }
    fn stroke_circle(&mut self, _cx: f32, _cy: f32, _r: f32, _c: Rgba, _s: StrokeStyle) {
        self.call();
    }
    fn stroke_line(&mut self, _x0: f32, _y0: f32, _x1: f32, _y1: f32, _c: Rgba, _s: StrokeStyle) {
        self.call();
    }
    fn stroke_polyline(&mut self, _p: &[(f32, f32)], _closed: bool, _c: Rgba, _s: StrokeStyle) {
        self.call();
    }
    fn stroke_polyline_linear_gradient(&mut self, _p: &[(f32, f32)], _closed: bool, _x0: f32, _y0: f32, _x1: f32, _y1: f32, _g: &[GradientStop], _s: StrokeStyle) {
        self.call();
    }
    fn fill_polygon(&mut self, _p: &[(f32, f32)], _c: Rgba) {
        self.call();
    }
    fn fill_path(&mut self, _cmds: &[PathCmd], _c: Rgba) {
        self.call();
    }
    fn fill_path_radial_gradient(&mut self, _cmds: &[PathCmd], _gx: f32, _gy: f32, _gr: f32, _s: &[GradientStop]) {
        self.call();
    }
    fn stroke_path(&mut self, _cmds: &[PathCmd], _c: Rgba, _s: StrokeStyle) {
        self.call();
    }
    fn register_sprite(&mut self, id: SpriteId, bitmap: &BitmapRgba) {
        if self.sprites.insert(id, bitmap.data.len() as u64).is_none() {
            self.now.new_textures += 1;
            self.now.texture_bytes += bitmap.data.len() as u64;
        }
    }
    fn has_sprite(&self, id: SpriteId) -> bool {
        self.sprites.contains_key(&id)
    }
    fn release_sprite(&mut self, id: SpriteId) {
        self.sprites.remove(&id);
    }
    fn draw_sprite(&mut self, _id: SpriteId, _x: f32, _y: f32, _w: f32, _h: f32, _a: f32) {
        self.call();
        self.now.sprite_draws += 1;
    }
    fn draw_cached_layer(&mut self, key: LayerKey, _x: f32, _y: f32, build: &mut dyn FnMut(&mut dyn Painter)) {
        self.call();
        if self.layers.get(&key.slot) != Some(&key) {
            self.layers.insert(key.slot, key);
            self.now.layer_builds += 1;
            build(self);
        }
    }
    fn measure_text(&mut self, text: &str, size_px: f32, _bold: bool) -> f32 {
        text.chars().count() as f32 * size_px * 0.6
    }
    fn draw_text(&mut self, _text: &str, _x: f32, _y: f32, _s: TextStyle) {
        self.call();
        self.now.text_draws += 1;
    }
}

/// A made-up sheet: `frames` upright frames, each a different shade.
fn sheet(frames: u32) -> Vec<u8> {
    let (w, h) = (PORTRAIT_W, PORTRAIT_H * frames);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let f = y / PORTRAIT_H;
        for x in 0..w {
            rgba.extend_from_slice(&[(40 + f * 17) as u8, (80 + x / 3) as u8, (120 + (y % PORTRAIT_H) / 3) as u8, 255]);
        }
    }
    rgba
}

fn main() {
    let mut frames = 1500u32;
    let (mut width, mut height) = (1920.0f32, 1080.0f32);
    let mut portraits = String::from("animated");
    let mut repick_every = 0u32;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let v = args.next().unwrap_or_default();
        match a.as_str() {
            "--frames" => frames = v.parse().expect("--frames"),
            "--width" => width = v.parse().expect("--width"),
            "--height" => height = v.parse().expect("--height"),
            "--portraits" => portraits = v,
            "--repick-every" => repick_every = v.parse().expect("--repick-every"),
            other => panic!("unknown argument {other}"),
        }
    }
    let viewport = Viewport::compute(width, height, 1.0, 1.0);
    let mut app = ClientApp::new(0x4399, None);
    let setup = MatchSetup {
        preset: DuelPreset::VsLaika,
        slots: std::iter::once(SlotRole::Human(0)).chain(std::iter::repeat_n(SlotRole::Laika, 7)).collect(),
        player_names: (1..=8).map(|i| format!("选手 {i}")).collect(),
        teams: vec![Some(0), Some(0), Some(1), Some(1), Some(2), Some(2), Some(3), Some(3)],
        mode: tank_core::MatchMode::Brawl,
        brawl: false,
        large_maze: true,
        max_bullets: 6,
        crate_max: 5,
        crate_interval_mult: 0.5,
        use_smooth_collision: true,
        seed: 0x4399_8888,
    };
    app.session_mut().start_match(setup);
    app.set_menu_open(false);
    let pick_all = |app: &mut ClientApp, round: u8| {
        for seat in 0..8u8 {
            let key = PortraitKey::Local(seat);
            let jpeg = tank_net::stand_in_jpeg(144, 192, round);
            match portraits.as_str() {
                "none" => {}
                "still" => app.portrait_picked(key, jpeg, PORTRAIT_W, PORTRAIT_H, sheet(1)),
                "animated" => {
                    let file = encode_animated_portrait(PORTRAIT_W as u16, PORTRAIT_H as u16, &[80; 12], &jpeg).unwrap();
                    app.portrait_picked(key, file, PORTRAIT_W, PORTRAIT_H * 12, sheet(12));
                }
                other => panic!("--portraits none|still|animated, not {other}"),
            }
        }
        let _ = app.drain_host_commands();
    };
    pick_all(&mut app, 0);
    let mut repicks = 0u8;

    let mut painter = CountingPainter { width: width as u32, height: height as u32, ..CountingPainter::default() };
    let mut total = Counts::default();
    let mut max = Counts::default();
    let mut restarts = 0u32;
    for f in 0..frames {
        painter.now = Counts::default();
        let _ = app.render_frame(&mut painter, viewport, if f == 0 { None } else { Some(1000.0 / 60.0) });
        let _ = app.drain_host_commands();
        let c = &painter.now;
        for (t, m, v) in [
            (&mut total.draw_calls, &mut max.draw_calls, c.draw_calls),
            (&mut total.sprite_draws, &mut max.sprite_draws, c.sprite_draws),
            (&mut total.text_draws, &mut max.text_draws, c.text_draws),
            (&mut total.layer_builds, &mut max.layer_builds, c.layer_builds),
            (&mut total.new_textures, &mut max.new_textures, c.new_textures),
            (&mut total.texture_bytes, &mut max.texture_bytes, c.texture_bytes),
        ] {
            *t += v;
            *m = (*m).max(v);
        }
        if repick_every > 0 && f > 0 && f % repick_every == 0 {
            repicks = repicks.wrapping_add(1);
            pick_all(&mut app, repicks);
        }
        if app.session().snapshot().tanks().iter().filter(|t| t.alive).count() <= 1 {
            app.session_mut().restart_round();
            restarts += 1;
        }
    }
    let n = f64::from(frames.max(1));
    println!(
        "{{\"frames\":{frames},\"width\":{width},\"height\":{height},\"portraits\":\"{portraits}\",\"rounds_restarted\":{restarts},\
\"avg\":{{\"draw_calls\":{:.1},\"sprite_draws\":{:.1},\"text_draws\":{:.1},\"layer_builds\":{:.3},\"new_textures\":{:.3}}},\
\"max\":{{\"draw_calls\":{},\"sprite_draws\":{},\"text_draws\":{},\"layer_builds\":{},\"new_textures\":{}}},\
\"textures_total\":{},\"texture_bytes_total\":{},\"repicks\":{repicks},\
\"held_at_end\":{{\"textures\":{},\"texture_bytes\":{},\"client_pixel_bytes\":{}}}}}",
        total.draw_calls as f64 / n,
        total.sprite_draws as f64 / n,
        total.text_draws as f64 / n,
        total.layer_builds as f64 / n,
        total.new_textures as f64 / n,
        max.draw_calls,
        max.sprite_draws,
        max.text_draws,
        max.layer_builds,
        max.new_textures,
        total.new_textures,
        total.texture_bytes,
        painter.sprites.len(),
        painter.sprites.values().sum::<u64>(),
        app.portrait_pixels_held(),
    );
}
