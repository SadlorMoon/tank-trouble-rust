//! Thin `wasm-bindgen` + `web-sys` Canvas 2D shell for `tank_client` and T6.0 benchmark entry.

pub mod canvas2d_painter;
pub mod play_shell;
pub mod web_audio;

pub use canvas2d_painter::WebCanvas2dPainter;
pub use play_shell::boot_play_shell;
pub use web_audio::WebAudioMixer;

use std::sync::Once;

use tank_client::painter::{
    Affine2d, LayerKey, Painter, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
};
use tank_client::{
    default_4399_skin_paths, BusyBenchHarness, BusyFrameCounts, DeathRayRenderStyle, RawAssetPack,
    ShowcaseEffect, VfxShowcase,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, HtmlElement, Performance};

const SIM_STEP_MS: f64 = 40.0;
const MAX_CATCHUP_STEPS: u32 = 4;
const ROLLING_WINDOW: usize = 300;
const FIVE_MIN_TARGET_SEC: f64 = 300.0;
const DPR_CAP_MOBILE_DEFAULT: f32 = 2.0;
const DPR_CAP_NATIVE_UNCAPPED: f32 = 4.0;
const PANIC_BANNER_ID: &str = "__tank_rust_panic_banner__";
const TELEMETRY_LAYER_SLOT: u8 = 200;
const TELEMETRY_REFRESH_INTERVAL_FRAMES: u64 = 15;
const HUD_LAYER_PAD: f32 = 2.0;

// Logical HUD card geometry (scaled by `viewport.dpr * ui_css_scale`).
const HUD_REF_WIDTH_CSS: f32 = 496.0;
const HUD_CARD_X: f32 = 10.0;
const HUD_CARD_Y: f32 = 10.0;
const HUD_CARD_W: f32 = 472.0;
const HUD_CARD_H: f32 = 188.0;

const BTN_Y: f32 = 152.0;
const BTN_H: f32 = 32.0;
const BTN_DPR_X: f32 = 20.0;
const BTN_DPR_W: f32 = 138.0;
const BTN_RST_X: f32 = 165.0;
const BTN_RST_W: f32 = 118.0;
const BTN_CPY_X: f32 = 290.0;
const BTN_CPY_W: f32 = 142.0;

static PANIC_HOOK_ONCE: Once = Once::new();

/// Installs a browser-visible Rust panic hook (logs to `console.error` and mounts a visible
/// red top banner so panics never result in a silent white screen, per ROADMAP #13).
#[wasm_bindgen]
pub fn install_panic_hook() {
    PANIC_HOOK_ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let msg = format!("[tank_web panic] {info}");
            web_sys::console::error_1(&JsValue::from_str(&msg));
            show_panic_banner(&msg);
        }));
    });
}

fn show_panic_banner(message: &str) {
    let Some(win) = web_sys::window() else {
        return;
    };
    let Some(doc) = win.document() else {
        return;
    };
    let banner_el = match doc.get_element_by_id(PANIC_BANNER_ID) {
        Some(existing) => existing,
        None => {
            let Ok(created) = doc.create_element("div") else {
                return;
            };
            created.set_id(PANIC_BANNER_ID);
            if let Some(body) = doc.body() {
                let _ = body.insert_adjacent_element("beforeend", &created);
            }
            created
        }
    };
    if let Ok(html_el) = banner_el.dyn_into::<HtmlElement>() {
        html_el.style().set_css_text(
            "position:fixed;top:0;left:0;right:0;z-index:2147483647;\
             background:rgba(185,28,28,0.96);color:#ffffff;padding:12px 16px;\
             font:600 13px/1.45 ui-monospace,SFMono-Regular,Consolas,monospace;\
             white-space:pre-wrap;word-break:break-word;\
             border-bottom:2px solid #fca5a5;box-shadow:0 4px 18px rgba(0,0,0,0.45);",
        );
        html_el.set_inner_text(&format!(
            "Rust 前端运行出错（完整栈已输出到浏览器控制台）：\n{message}"
        ));
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct MinuteBucket {
    frames: u64,
    duration_ms: f64,
    draw_ms_sum: f64,
    draw_ms_max: f64,
}

impl MinuteBucket {
    #[inline]
    fn avg_fps(self) -> f64 {
        if self.frames > 0 && self.duration_ms > 0.0 {
            (self.frames as f64) * 1000.0 / self.duration_ms
        } else {
            0.0
        }
    }

    #[inline]
    fn avg_draw_ms(self) -> f64 {
        if self.frames > 0 {
            self.draw_ms_sum / (self.frames as f64)
        } else {
            0.0
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct RollingSummary {
    sample_count: usize,
    fps: f64,
    raf_avg_ms: f64,
    draw_avg_ms: f64,
    draw_p50_ms: f64,
    draw_p95_ms: f64,
    draw_p99_ms: f64,
    draw_max_ms: f64,
}

struct BenchStats {
    draw_ring: [f64; ROLLING_WINDOW],
    draw_cursor: usize,
    draw_len: usize,
    raf_ring: [f64; ROLLING_WINDOW],
    raf_cursor: usize,
    raf_len: usize,
    total_frames: u64,
    total_raf_intervals: u64,
    elapsed_ms: f64,
    all_time_draw_sum_ms: f64,
    all_time_draw_max_ms: f64,
    draw_over_4ms: u64,
    draw_over_8ms: u64,
    draw_over_16_7ms: u64,
    draw_over_25ms: u64,
    raf_over_16_7ms: u64,
    raf_over_25ms: u64,
    minute_buckets: [MinuteBucket; 5],
    cached_summary: RollingSummary,
}

impl BenchStats {
    fn new() -> Self {
        Self {
            draw_ring: [0.0; ROLLING_WINDOW],
            draw_cursor: 0,
            draw_len: 0,
            raf_ring: [0.0; ROLLING_WINDOW],
            raf_cursor: 0,
            raf_len: 0,
            total_frames: 0,
            total_raf_intervals: 0,
            elapsed_ms: 0.0,
            all_time_draw_sum_ms: 0.0,
            all_time_draw_max_ms: 0.0,
            draw_over_4ms: 0,
            draw_over_8ms: 0,
            draw_over_16_7ms: 0,
            draw_over_25ms: 0,
            raf_over_16_7ms: 0,
            raf_over_25ms: 0,
            minute_buckets: [MinuteBucket::default(); 5],
            cached_summary: RollingSummary::default(),
        }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    fn record_frame(&mut self, draw_ms: f64, raf_dt_ms: Option<f64>) {
        let clean_draw = if draw_ms.is_finite() && draw_ms >= 0.0 {
            draw_ms
        } else {
            0.0
        };

        self.draw_ring[self.draw_cursor] = clean_draw;
        self.draw_cursor = (self.draw_cursor + 1) % ROLLING_WINDOW;
        if self.draw_len < ROLLING_WINDOW {
            self.draw_len += 1;
        }

        self.total_frames += 1;
        self.all_time_draw_sum_ms += clean_draw;
        if clean_draw > self.all_time_draw_max_ms {
            self.all_time_draw_max_ms = clean_draw;
        }
        if clean_draw > 4.0 {
            self.draw_over_4ms += 1;
        }
        if clean_draw > 8.0 {
            self.draw_over_8ms += 1;
        }
        if clean_draw > 16.7 {
            self.draw_over_16_7ms += 1;
        }
        if clean_draw > 25.0 {
            self.draw_over_25ms += 1;
        }

        if let Some(dt) = raf_dt_ms {
            if dt.is_finite() && dt > 0.0 && dt <= 1000.0 {
                self.raf_ring[self.raf_cursor] = dt;
                self.raf_cursor = (self.raf_cursor + 1) % ROLLING_WINDOW;
                if self.raf_len < ROLLING_WINDOW {
                    self.raf_len += 1;
                }
                self.total_raf_intervals += 1;
                if dt > 16.7 {
                    self.raf_over_16_7ms += 1;
                }
                if dt > 25.0 {
                    self.raf_over_25ms += 1;
                }

                let prev_elapsed_ms = self.elapsed_ms;
                self.elapsed_ms += dt;
                let bucket_idx = (prev_elapsed_ms / 60_000.0).floor() as usize;
                if bucket_idx < self.minute_buckets.len() {
                    let b = &mut self.minute_buckets[bucket_idx];
                    b.frames += 1;
                    b.duration_ms += dt;
                    b.draw_ms_sum += clean_draw;
                    if clean_draw > b.draw_ms_max {
                        b.draw_ms_max = clean_draw;
                    }
                }
            }
        }

        if self.total_frames <= 5
            || self.total_frames.is_multiple_of(6)
            || self.total_frames % TELEMETRY_REFRESH_INTERVAL_FRAMES == 1
        {
            self.cached_summary = self.compute_rolling_summary();
        }
    }

    fn compute_rolling_summary(&self) -> RollingSummary {
        if self.draw_len == 0 {
            return RollingSummary::default();
        }
        let mut sorted = [0.0_f64; ROLLING_WINDOW];
        sorted[..self.draw_len].copy_from_slice(&self.draw_ring[..self.draw_len]);
        sorted[..self.draw_len].sort_by(f64::total_cmp);

        let sum_draw: f64 = sorted[..self.draw_len].iter().copied().sum();
        let draw_avg_ms = sum_draw / (self.draw_len as f64);
        let draw_p50_ms = percentile_sorted(&sorted[..self.draw_len], 0.50);
        let draw_p95_ms = percentile_sorted(&sorted[..self.draw_len], 0.95);
        let draw_p99_ms = percentile_sorted(&sorted[..self.draw_len], 0.99);
        let draw_max_ms = sorted[self.draw_len - 1];

        let (raf_avg_ms, fps) = if self.raf_len > 0 {
            let sum_raf: f64 = self.raf_ring[..self.raf_len].iter().copied().sum();
            let avg = sum_raf / (self.raf_len as f64);
            let fps_val = if avg > 0.0 { 1000.0 / avg } else { 0.0 };
            (avg, fps_val)
        } else {
            (0.0, 0.0)
        };

        RollingSummary {
            sample_count: self.draw_len,
            fps,
            raf_avg_ms,
            draw_avg_ms,
            draw_p50_ms,
            draw_p95_ms,
            draw_p99_ms,
            draw_max_ms,
        }
    }

    #[inline]
    fn elapsed_sec(&self) -> f64 {
        self.elapsed_ms / 1000.0
    }

    #[inline]
    fn all_time_avg_fps(&self) -> f64 {
        if self.total_raf_intervals > 0 && self.elapsed_ms > 0.0 {
            (self.total_raf_intervals as f64) * 1000.0 / self.elapsed_ms
        } else {
            0.0
        }
    }

    #[inline]
    fn all_time_avg_draw_ms(&self) -> f64 {
        if self.total_frames > 0 {
            self.all_time_draw_sum_ms / (self.total_frames as f64)
        } else {
            0.0
        }
    }

    fn five_min_retention_pct(&self) -> f64 {
        let m1 = self.minute_buckets[0].avg_fps();
        let m5 = self.minute_buckets[4].avg_fps();
        if m1 > 0.0 && m5 > 0.0 {
            (m5 / m1) * 100.0
        } else {
            100.0
        }
    }

    fn five_min_no_drop_pass(&self) -> bool {
        if self.elapsed_sec() + 0.05 < FIVE_MIN_TARGET_SEC {
            return false;
        }
        let m1 = self.minute_buckets[0].avg_fps();
        let m5 = self.minute_buckets[4].avg_fps();
        m5 >= 55.0 && (m1 <= 0.0 || m5 >= m1 * 0.90)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BenchVerdict {
    fps_60_pass: bool,
    desktop_draw_le_4ms_pass: bool,
    desktop_p95_le_4ms_pass: bool,
    mobile_draw_le_8ms_pass: bool,
    mobile_p95_le_8ms_pass: bool,
    five_min_no_drop_pass: bool,
    fps_120_pass: bool,
    full_120hz_budget_pass: bool,
}

fn evaluate_verdict(rolling: &RollingSummary, five_min_no_drop_pass: bool) -> BenchVerdict {
    let has_samples = rolling.sample_count > 0;
    let fps_60_pass = rolling.fps >= 56.0;
    let desktop_draw_le_4ms_pass = has_samples && rolling.draw_avg_ms <= 4.0;
    let desktop_p95_le_4ms_pass = has_samples && rolling.draw_p95_ms <= 4.0;
    let mobile_draw_le_8ms_pass = has_samples && rolling.draw_avg_ms <= 8.0;
    let mobile_p95_le_8ms_pass = has_samples && rolling.draw_p95_ms <= 8.0;
    let fps_120_pass = has_samples && rolling.fps >= 110.0;
    let full_120hz_budget_pass =
        fps_120_pass && rolling.draw_avg_ms <= 4.0 && rolling.draw_p95_ms <= 6.5;

    BenchVerdict {
        fps_60_pass,
        desktop_draw_le_4ms_pass,
        desktop_p95_le_4ms_pass,
        mobile_draw_le_8ms_pass,
        mobile_p95_le_8ms_pass,
        five_min_no_drop_pass,
        fps_120_pass,
        full_120hz_budget_pass,
    }
}

#[inline]
fn hash_mix_u64(mut h: u64, val: u64) -> u64 {
    h ^= val;
    h = h.wrapping_mul(0x517c_c1b7_2722_0a95);
    h ^ (h >> 32)
}

#[inline]
fn percentile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (((sorted.len() - 1) as f64) * q.clamp(0.0, 1.0)).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[inline]
fn json_f64(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[inline]
fn json_f32(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn build_paths_json(paths: &[&str]) -> String {
    let mut out = String::from("[");
    for (idx, path) in paths.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&escape_json_str(path));
    }
    out.push(']');
    out
}

// Count decoded response bodies, never transferSize (which may be zero on cache hits).
// Missing or privacy-redacted Resource Timing data is unknown, not a zero-byte module.
fn measured_wasm_size(performance: &Performance) -> u32 {
    let resources = performance.get_entries_by_type("resource");
    for i in (0..resources.length()).rev() {
        let entry = resources.get(i);
        let field = |key: &str| js_sys::Reflect::get(&entry, &key.into()).ok();
        let Some(url) = field("name").and_then(|n| n.as_string()) else { continue };
        if url.split(['?', '#']).next().is_some_and(|p| p.ends_with("/tank_web_bg.wasm")) {
            if let Some(size) = field("decodedBodySize").and_then(|n| n.as_f64()).filter(|&n| n > 0.) {
                return size as u32;
            }
        }
    }
    0
}

fn skin_totals(pack: &RawAssetPack, explicit: Option<u32>) -> (u32, u32) {
    let bytes = explicit.unwrap_or_else(|| pack.files.values().fold(0u32, |n, b| n.saturating_add(b.len() as u32)));
    (pack.files.len() as u32, bytes)
}

#[wasm_bindgen]
pub struct BenchApp {
    painter: WebCanvas2dPainter,
    performance: Performance,
    harness: BusyBenchHarness,
    skin_pack: RawAssetPack,
    skin_files_loaded: u32,
    explicit_skin_bytes: Option<u32>,
    wasm_bytes: u32,
    skin_bytes: u32,
    max_dpr: f32,
    raw_dpr: f32,
    last_viewport: Viewport,
    last_counts: BusyFrameCounts,
    last_raf_ms: Option<f64>,
    accum_ms: f64,
    stats: BenchStats,
    copy_flash_frames: u32,
    hide_hud: bool,
    telemetry_cache_epoch: u64,
    telemetry_last_refresh_frame: u64,
}

#[wasm_bindgen]
impl BenchApp {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas_id: &str) -> Result<BenchApp, JsValue> {
        install_panic_hook();

        let window = web_sys::window().ok_or_else(|| JsValue::from_str("Missing global Window"))?;
        let document = window
            .document()
            .ok_or_else(|| JsValue::from_str("Missing window.document"))?;
        let performance = window
            .performance()
            .ok_or_else(|| JsValue::from_str("Missing window.performance"))?;
        let element = document
            .get_element_by_id(canvas_id)
            .ok_or_else(|| JsValue::from_str(&format!("Canvas #{canvas_id} not found")))?;
        let canvas = element
            .dyn_into::<HtmlCanvasElement>()
            .map_err(|_| JsValue::from_str(&format!("#{canvas_id} is not an HtmlCanvasElement")))?;

        let painter = WebCanvas2dPainter::new(document, canvas)?;
        let harness = BusyBenchHarness::new(None);
        let initial_viewport = Viewport::compute(960.0, 640.0, 1.0, DPR_CAP_MOBILE_DEFAULT);

        let wasm_bytes = measured_wasm_size(&performance);
        Ok(BenchApp {
            painter,
            performance,
            harness,
            skin_pack: RawAssetPack::new(),
            skin_files_loaded: 0,
            explicit_skin_bytes: None,
            wasm_bytes,
            skin_bytes: 0,
            max_dpr: DPR_CAP_MOBILE_DEFAULT,
            raw_dpr: 1.0,
            last_viewport: initial_viewport,
            last_counts: BusyFrameCounts::default(),
            last_raf_ms: None,
            accum_ms: 0.0,
            stats: BenchStats::new(),
            copy_flash_frames: 0,
            hide_hud: false,
            telemetry_cache_epoch: 0,
            telemetry_last_refresh_frame: 0,
        })
    }

    pub fn skin_asset_paths_json(&self) -> String {
        build_paths_json(default_4399_skin_paths())
    }

    pub fn add_skin_asset(&mut self, rel_path: &str, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.skin_pack.insert(rel_path, bytes.to_vec());
        (self.skin_files_loaded, self.skin_bytes) = skin_totals(&self.skin_pack, self.explicit_skin_bytes);
    }

    pub fn apply_skin_pack(&mut self) {
        self.painter.clear_sprites();
        self.painter.clear_cached_layers();
        if self.skin_pack.is_empty() {
            self.harness.set_skin_pack(None);
        } else {
            self.harness.set_skin_pack(Some(&self.skin_pack));
        }
    }

    pub fn set_wasm_bytes(&mut self, wasm_bytes: u32, skin_bytes: u32) {
        self.wasm_bytes = if wasm_bytes == 0 { measured_wasm_size(&self.performance) } else { wasm_bytes };
        self.explicit_skin_bytes = (skin_bytes > 0).then_some(skin_bytes);
        (self.skin_files_loaded, self.skin_bytes) = skin_totals(&self.skin_pack, self.explicit_skin_bytes);
    }

    pub fn set_max_dpr(&mut self, max_dpr: f32) {
        if max_dpr.is_finite() && max_dpr >= 1.0 {
            self.max_dpr = max_dpr.clamp(1.0, 8.0);
        }
    }

    pub fn toggle_dpr_cap(&mut self) -> f32 {
        self.max_dpr = if (self.max_dpr - DPR_CAP_MOBILE_DEFAULT).abs() < 0.05 {
            DPR_CAP_NATIVE_UNCAPPED
        } else {
            DPR_CAP_MOBILE_DEFAULT
        };
        self.max_dpr
    }

    pub fn reset_stats(&mut self) {
        self.stats.reset();
        self.last_raf_ms = None;
        self.accum_ms = 0.0;
        self.telemetry_cache_epoch = self.telemetry_cache_epoch.wrapping_add(1);
        self.telemetry_last_refresh_frame = 0;
    }

    pub fn on_visibility_hidden(&mut self) {
        self.last_raf_ms = None;
        self.accum_ms = 0.0;
    }

    /// Marks the copy-JSON button as recently copied so the Rust HUD flashes visual confirmation.
    pub fn mark_copied(&mut self) {
        self.copy_flash_frames = 90;
    }

    pub fn set_hide_hud(&mut self, hide: bool) {
        self.hide_hud = hide;
    }

    pub fn toggle_hud(&mut self) -> bool {
        self.hide_hud = !self.hide_hud;
        self.hide_hud
    }

    /// Hit-tests a pointer tap/click (in CSS pixels relative to canvas top-left) against the
    /// Rust-drawn telemetry panel buttons for touch-only mobile operation.
    /// Returns `"dpr"`, `"reset"`, `"copy"`, or `""`.
    pub fn handle_canvas_tap(&mut self, css_x: f32, css_y: f32) -> String {
        if self.hide_hud {
            return String::new();
        }
        let ui_css_scale = (self.last_viewport.css_width / HUD_REF_WIDTH_CSS).clamp(0.68, 1.0);
        let hx = css_x / ui_css_scale;
        let hy = css_y / ui_css_scale;

        if !(HUD_CARD_X..=HUD_CARD_X + HUD_CARD_W).contains(&hx)
            || !(HUD_CARD_Y..=HUD_CARD_Y + HUD_CARD_H).contains(&hy)
        {
            return String::new();
        }

        if (BTN_Y - 4.0..=BTN_Y + BTN_H + 6.0).contains(&hy) {
            if (BTN_DPR_X..=BTN_DPR_X + BTN_DPR_W).contains(&hx) {
                self.toggle_dpr_cap();
                return String::from("dpr");
            }
            if (BTN_RST_X..=BTN_RST_X + BTN_RST_W).contains(&hx) {
                self.reset_stats();
                return String::from("reset");
            }
            if (BTN_CPY_X..=BTN_CPY_X + BTN_CPY_W).contains(&hx) {
                self.mark_copied();
                return String::from("copy");
            }
        }

        // Tapping the upper body of the telemetry card toggles DPR cap for quick mobile testing.
        self.toggle_dpr_cap();
        String::from("dpr")
    }

    pub fn frame(
        &mut self,
        now_ms: f64,
        css_w: f32,
        css_h: f32,
        raw_dpr: f32,
    ) -> Result<(), JsValue> {
        let clean_raw_dpr = if raw_dpr.is_finite() && raw_dpr > 0.0 {
            raw_dpr
        } else {
            1.0
        };
        self.raw_dpr = clean_raw_dpr;

        let viewport = Viewport::compute(css_w, css_h, clean_raw_dpr, self.max_dpr);
        self.painter
            .ensure_backing_size(viewport.backing_width, viewport.backing_height);
        self.last_viewport = viewport;

        let raf_dt_ms = match self.last_raf_ms {
            Some(prev_ms) => {
                let dt = (now_ms - prev_ms).max(0.0);
                if dt <= 1000.0 {
                    self.accum_ms += dt.min(SIM_STEP_MS * f64::from(MAX_CATCHUP_STEPS));
                    let mut steps = 0;
                    while self.accum_ms >= SIM_STEP_MS && steps < MAX_CATCHUP_STEPS {
                        self.harness.step_25hz();
                        self.accum_ms -= SIM_STEP_MS;
                        steps += 1;
                    }
                    if self.accum_ms >= SIM_STEP_MS {
                        self.accum_ms %= SIM_STEP_MS;
                    }
                    Some(dt)
                } else {
                    // Tab resumed from throttling/sleep before visibility event: avoid catch-up burst.
                    self.accum_ms = 0.0;
                    None
                }
            }
            None => {
                if self.harness.tick() == 0 {
                    self.harness.step_25hz();
                }
                self.accum_ms = 0.0;
                None
            }
        };
        self.last_raf_ms = Some(now_ms);

        let alpha = ((self.accum_ms / SIM_STEP_MS).clamp(0.0, 1.0)) as f32;

        // Precisely measure Rust battlefield scene draw + Canvas 2D submission time.
        let t0 = self.performance.now();
        let counts = self.harness.render_frame(&mut self.painter, viewport, alpha);
        let draw_ms = (self.performance.now() - t0).max(0.0);

        self.last_counts = counts;
        self.stats.record_frame(draw_ms, raf_dt_ms);
        if self.copy_flash_frames > 0 {
            self.copy_flash_frames -= 1;
        }

        if !self.hide_hud {
            self.draw_telemetry_panel(viewport);
        }
        Ok(())
    }

    pub fn report_json(&self) -> String {
        let rolling = self.stats.compute_rolling_summary();
        let vp = self.last_viewport;
        let counts = self.last_counts;
        let elapsed_sec = self.stats.elapsed_sec();
        let progress_pct = ((elapsed_sec / FIVE_MIN_TARGET_SEC) * 100.0).clamp(0.0, 100.0);
        let completed_5m = elapsed_sec >= FIVE_MIN_TARGET_SEC;
        let m1_fps = self.stats.minute_buckets[0].avg_fps();
        let m5_fps = self.stats.minute_buckets[4].avg_fps();
        let retention_pct = self.stats.five_min_retention_pct();

        let verdict = evaluate_verdict(&rolling, self.stats.five_min_no_drop_pass());

        let b = &self.stats.minute_buckets;
        format!(
            "{{\n\
  \"benchmark\": \"T6.0_WebCanvas2D_BusyScene\",\n\
  \"tick\": {tick},\n\
  \"elapsed_sec\": {elapsed:.2},\n\
  \"total_frames\": {total_frames},\n\
  \"viewport\": {{\n\
    \"css_width\": {css_w:.1},\n\
    \"css_height\": {css_h:.1},\n\
    \"raw_dpr\": {raw_dpr:.3},\n\
    \"effective_dpr\": {eff_dpr:.3},\n\
    \"max_dpr_cap\": {max_dpr:.2},\n\
    \"backing_width\": {bw},\n\
    \"backing_height\": {bh},\n\
    \"stage_scale\": {stage_scale:.4}\n\
  }},\n\
  \"payload\": {{\n\
    \"size_basis\": \"decoded_body_bytes_not_network_transfer\",\n\
    \"wasm_bytes\": {wasm_bytes},\n\
    \"wasm_kb\": {wasm_kb},\n\
    \"skin_bytes\": {skin_bytes},\n\
    \"skin_kb\": {skin_kb:.1},\n\
    \"skin_files_loaded\": {skin_files}\n\
  }},\n\
  \"rolling_300f\": {{\n\
    \"sample_count\": {samples},\n\
    \"fps\": {fps:.2},\n\
    \"raf_avg_ms\": {raf_avg:.3},\n\
    \"draw_avg_ms\": {draw_avg:.3},\n\
    \"draw_p50_ms\": {draw_p50:.3},\n\
    \"draw_p95_ms\": {draw_p95:.3},\n\
    \"draw_p99_ms\": {draw_p99:.3},\n\
    \"draw_max_ms\": {draw_max:.3}\n\
  }},\n\
  \"all_time\": {{\n\
    \"avg_fps\": {all_fps:.2},\n\
    \"draw_avg_ms\": {all_draw_avg:.3},\n\
    \"draw_max_ms\": {all_draw_max:.3},\n\
    \"draw_over_4ms_frames\": {over_4},\n\
    \"draw_over_8ms_frames\": {over_8},\n\
    \"draw_over_16_7ms_frames\": {over_16_7},\n\
    \"draw_over_25ms_frames\": {over_25},\n\
    \"raf_over_16_7ms_frames\": {raf_16_7},\n\
    \"raf_over_25ms_frames\": {raf_25}\n\
  }},\n\
  \"five_minute_stability\": {{\n\
    \"target_sec\": 300.0,\n\
    \"completed\": {completed_5m},\n\
    \"progress_pct\": {progress_pct:.1},\n\
    \"minute_1_avg_fps\": {m1_fps:.2},\n\
    \"minute_5_avg_fps\": {m5_fps:.2},\n\
    \"minute_fps\": [{mf0:.2}, {mf1:.2}, {mf2:.2}, {mf3:.2}, {mf4:.2}],\n\
    \"minute_draw_avg_ms\": [{md0:.3}, {md1:.3}, {md2:.3}, {md3:.3}, {md4:.3}],\n\
    \"fps_retention_pct\": {retention:.1}\n\
  }},\n\
  \"scene_counts\": {{\n\
    \"tanks\": {tanks},\n\
    \"projectiles\": {proj},\n\
    \"clouds\": {clouds},\n\
    \"sparks\": {sparks},\n\
    \"mines\": {mines},\n\
    \"lasers\": {lasers},\n\
    \"death_rays\": {rays}\n\
  }},\n\
  \"verdict\": {{\n\
    \"fps_60_pass\": {fps_60_pass},\n\
    \"desktop_draw_le_4ms_pass\": {desktop_draw_pass},\n\
    \"desktop_p95_le_4ms_pass\": {desktop_p95_pass},\n\
    \"mobile_draw_le_8ms_pass\": {mobile_draw_pass},\n\
    \"mobile_p95_le_8ms_pass\": {mobile_p95_pass},\n\
    \"five_min_no_drop_pass\": {five_min_pass},\n\
    \"fps_120_pass\": {fps_120_pass},\n\
    \"full_120hz_budget_pass\": {full_120hz_pass}\n\
  }}\n\
}}",
            tick = self.harness.tick(),
            elapsed = json_f64(elapsed_sec),
            total_frames = self.stats.total_frames,
            css_w = json_f32(vp.css_width),
            css_h = json_f32(vp.css_height),
            raw_dpr = json_f32(self.raw_dpr),
            eff_dpr = json_f32(vp.dpr),
            max_dpr = json_f32(self.max_dpr),
            bw = vp.backing_width,
            bh = vp.backing_height,
            stage_scale = json_f32(vp.stage_scale),
            wasm_bytes = if self.wasm_bytes == 0 { "null".into() } else { self.wasm_bytes.to_string() },
            wasm_kb = if self.wasm_bytes == 0 { "null".into() } else { format!("{:.1}", f64::from(self.wasm_bytes)/1024.) },
            skin_bytes = self.skin_bytes,
            skin_kb = json_f64(f64::from(self.skin_bytes) / 1024.0),
            skin_files = self.skin_files_loaded,
            samples = rolling.sample_count,
            fps = json_f64(rolling.fps),
            raf_avg = json_f64(rolling.raf_avg_ms),
            draw_avg = json_f64(rolling.draw_avg_ms),
            draw_p50 = json_f64(rolling.draw_p50_ms),
            draw_p95 = json_f64(rolling.draw_p95_ms),
            draw_p99 = json_f64(rolling.draw_p99_ms),
            draw_max = json_f64(rolling.draw_max_ms),
            all_fps = json_f64(self.stats.all_time_avg_fps()),
            all_draw_avg = json_f64(self.stats.all_time_avg_draw_ms()),
            all_draw_max = json_f64(self.stats.all_time_draw_max_ms),
            over_4 = self.stats.draw_over_4ms,
            over_8 = self.stats.draw_over_8ms,
            over_16_7 = self.stats.draw_over_16_7ms,
            over_25 = self.stats.draw_over_25ms,
            raf_16_7 = self.stats.raf_over_16_7ms,
            raf_25 = self.stats.raf_over_25ms,
            completed_5m = completed_5m,
            progress_pct = json_f64(progress_pct),
            m1_fps = json_f64(m1_fps),
            m5_fps = json_f64(m5_fps),
            mf0 = json_f64(b[0].avg_fps()),
            mf1 = json_f64(b[1].avg_fps()),
            mf2 = json_f64(b[2].avg_fps()),
            mf3 = json_f64(b[3].avg_fps()),
            mf4 = json_f64(b[4].avg_fps()),
            md0 = json_f64(b[0].avg_draw_ms()),
            md1 = json_f64(b[1].avg_draw_ms()),
            md2 = json_f64(b[2].avg_draw_ms()),
            md3 = json_f64(b[3].avg_draw_ms()),
            md4 = json_f64(b[4].avg_draw_ms()),
            retention = json_f64(retention_pct),
            tanks = counts.tanks,
            proj = counts.projectiles,
            clouds = counts.clouds,
            sparks = counts.sparks,
            mines = counts.mines,
            lasers = counts.lasers,
            rays = counts.death_rays,
            fps_60_pass = verdict.fps_60_pass,
            desktop_draw_pass = verdict.desktop_draw_le_4ms_pass,
            desktop_p95_pass = verdict.desktop_p95_le_4ms_pass,
            mobile_draw_pass = verdict.mobile_draw_le_8ms_pass,
            mobile_p95_pass = verdict.mobile_p95_le_8ms_pass,
            five_min_pass = verdict.five_min_no_drop_pass,
            fps_120_pass = verdict.fps_120_pass,
            full_120hz_pass = verdict.full_120hz_budget_pass,
        )
    }
}

impl BenchApp {
    fn draw_telemetry_panel(&mut self, viewport: Viewport) {
        let ui_css_scale = (viewport.css_width / HUD_REF_WIDTH_CSS).clamp(0.68, 1.0);
        let hud_scale = viewport.dpr * ui_css_scale;

        let total_frames = self.stats.total_frames;
        if total_frames <= 1
            || total_frames.saturating_sub(self.telemetry_last_refresh_frame)
                >= TELEMETRY_REFRESH_INTERVAL_FRAMES
        {
            self.telemetry_cache_epoch = self.telemetry_cache_epoch.wrapping_add(1);
            self.telemetry_last_refresh_frame = total_frames;
        }

        let elapsed_sec = self.stats.elapsed_sec();
        let completed_5m = elapsed_sec >= FIVE_MIN_TARGET_SEC;
        let copy_flashing = self.copy_flash_frames > 0;

        let mut content_hash = 0xcbf2_9ce4_8422_2325_u64;
        content_hash = hash_mix_u64(content_hash, self.telemetry_cache_epoch);
        content_hash = hash_mix_u64(content_hash, u64::from(viewport.backing_width));
        content_hash = hash_mix_u64(content_hash, u64::from(viewport.backing_height));
        content_hash = hash_mix_u64(content_hash, u64::from(viewport.dpr.to_bits()));
        content_hash = hash_mix_u64(content_hash, u64::from(hud_scale.to_bits()));
        content_hash = hash_mix_u64(content_hash, u64::from(self.raw_dpr.to_bits()));
        content_hash = hash_mix_u64(content_hash, u64::from(self.max_dpr.to_bits()));
        content_hash = hash_mix_u64(content_hash, u64::from(copy_flashing));
        content_hash = hash_mix_u64(content_hash, u64::from(self.skin_files_loaded));
        content_hash = hash_mix_u64(content_hash, u64::from(self.skin_bytes));
        content_hash = hash_mix_u64(content_hash, u64::from(self.wasm_bytes));
        content_hash = hash_mix_u64(content_hash, u64::from(completed_5m));

        let pad = HUD_LAYER_PAD;
        let local_w = HUD_CARD_W + pad * 2.0;
        let local_h = HUD_CARD_H + pad * 2.0;
        let layer_w = (local_w * hud_scale).ceil().max(1.0) as u32;
        let layer_h = (local_h * hud_scale).ceil().max(1.0) as u32;
        let dst_x = ((HUD_CARD_X - pad) * hud_scale).round();
        let dst_y = ((HUD_CARD_Y - pad) * hud_scale).round();

        let s = self.stats.cached_summary;
        let c = self.last_counts;
        let tick = self.harness.tick();
        let max_dpr = self.max_dpr;
        let raw_dpr = self.raw_dpr;
        let wasm_bytes = self.wasm_bytes;
        let skin_bytes = self.skin_bytes;
        let skin_files_loaded = self.skin_files_loaded;
        let draw_over_16_7ms = self.stats.draw_over_16_7ms;
        let raf_over_25ms = self.stats.raf_over_25ms;
        let m1_fps = self.stats.minute_buckets[0].avg_fps();
        let m5_fps = self.stats.minute_buckets[4].avg_fps();
        let five_min_ok = self.stats.five_min_no_drop_pass();

        let key = LayerKey {
            slot: TELEMETRY_LAYER_SLOT,
            content_hash,
            width: layer_w,
            height: layer_h,
        };

        self.painter.draw_cached_layer(key, dst_x, dst_y, &mut |layer| {
            let verdict = evaluate_verdict(&s, five_min_ok);
            let pc_ok = verdict.desktop_draw_le_4ms_pass;
            let mob_ok = verdict.mobile_draw_le_8ms_pass;
            let fps_ok = verdict.fps_60_pass;

            let badge_color = if (verdict.fps_120_pass && pc_ok) || (pc_ok && fps_ok) {
                Rgba::rgb(0x4ADE80)
            } else if mob_ok && fps_ok {
                Rgba::rgb(0xFACC15)
            } else {
                Rgba::rgb(0xF87171)
            };

            let total_secs = elapsed_sec.floor() as u64;
            let mm = total_secs / 60;
            let ss = total_secs % 60;
            let progress = ((elapsed_sec / FIVE_MIN_TARGET_SEC).clamp(0.0, 1.0)) as f32;

            let m1_label = if m1_fps > 0.0 {
                format!("{m1_fps:.1}")
            } else {
                String::from("--")
            };
            let m5_label = if m5_fps > 0.0 {
                format!("{m5_fps:.1}")
            } else {
                String::from("--")
            };
            let (stab_text, stab_color) = if !completed_5m {
                (
                    format!("进行中 {:.0}%", progress * 100.0),
                    Rgba::rgb(0x38BDF8),
                )
            } else if five_min_ok {
                (String::from("5m合格 PASS"), Rgba::rgb(0x4ADE80))
            } else {
                (String::from("5m掉帧 FAIL"), Rgba::rgb(0xF87171))
            };

            let cap_mode = if (max_dpr - DPR_CAP_MOBILE_DEFAULT).abs() < 0.05 {
                "2.0x省电"
            } else {
                "4.0x原生"
            };

            let wasm_kb = if wasm_bytes == 0 { "未知".into() } else { format!("{:.0}KB",f64::from(wasm_bytes)/1024.) };
            let skin_kb = f64::from(skin_bytes) / 1024.0;

            layer.set_transform(
                Affine2d::scale(hud_scale, hud_scale)
                    .pre_concat(Affine2d::translate(pad - HUD_CARD_X, pad - HUD_CARD_Y)),
            );

            // Frosted dark high-contrast panel backdrop
            layer.fill_rounded_rect(
                HUD_CARD_X,
                HUD_CARD_Y,
                HUD_CARD_W,
                HUD_CARD_H,
                10.0,
                Rgba::rgba(0x0B111E, 220),
            );
            layer.stroke_rounded_rect(
                HUD_CARD_X,
                HUD_CARD_Y,
                HUD_CARD_W,
                HUD_CARD_H,
                10.0,
                Rgba::rgba(0x94A3B8, 115),
                StrokeStyle::solid(1.0),
            );

            // Row 1: Title & 120Hz / Desktop / Mobile threshold verdict
            layer.draw_text(
                "T6.0 Rust WebCanvas2D 压测",
                20.0,
                20.0,
                TextStyle {
                    size_px: 13.0,
                    weight_bold: true,
                    color: Rgba::rgb(0xF8FAFC),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Top,
                },
            );
            let hz_tag = if verdict.full_120hz_budget_pass {
                "120Hz达标"
            } else if verdict.fps_120_pass {
                "120Hz"
            } else if verdict.fps_60_pass {
                "60Hz"
            } else {
                "低帧"
            };
            let verdict_str = format!(
                "{hz_tag} · 电脑≤4ms:{} · 手机≤8ms:{}",
                if pc_ok { "合格" } else { "超标" },
                if mob_ok { "合格" } else { "超标" }
            );
            layer.draw_text(
                &verdict_str,
                HUD_CARD_X + HUD_CARD_W - 10.0,
                21.0,
                TextStyle {
                    size_px: 11.5,
                    weight_bold: true,
                    color: badge_color,
                    align: TextAlign::Right,
                    baseline: TextBaseline::Top,
                },
            );

            // Row 2: Backing resolution, CSS size, effective vs raw DPR
            let line_res = format!(
                "分辨率: {}×{} px (CSS {:.0}×{:.0}) · DPR {:.2}x / 原生{:.2}x ({})",
                viewport.backing_width,
                viewport.backing_height,
                viewport.css_width,
                viewport.css_height,
                viewport.dpr,
                raw_dpr,
                cap_mode,
            );
            layer.draw_text(
                &line_res,
                20.0,
                41.0,
                TextStyle {
                    size_px: 11.2,
                    weight_bold: false,
                    color: Rgba::rgb(0xCBD5E1),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Top,
                },
            );

            // Row 3: FPS & Draw ms rolling 300-frame distribution
            let fps_draw_color = if fps_ok && mob_ok {
                Rgba::rgb(0x38BDF8)
            } else {
                Rgba::rgb(0xFCA5A5)
            };
            let line_perf = format!(
                "FPS {:5.1} | Draw avg {:.2} · P50 {:.2} · P95 {:.2} · P99 {:.2} · max {:.2} ms",
                s.fps, s.draw_avg_ms, s.draw_p50_ms, s.draw_p95_ms, s.draw_p99_ms, s.draw_max_ms,
            );
            layer.draw_text(
                &line_perf,
                20.0,
                59.0,
                TextStyle {
                    size_px: 11.6,
                    weight_bold: true,
                    color: fps_draw_color,
                    align: TextAlign::Left,
                    baseline: TextBaseline::Top,
                },
            );

            // Row 4: Busy scene entity counts
            let line_entities = format!(
                "同屏: 坦克{} · 子弹{} · 烟云{} · 火花{} · 雷{}/激{}/死光{} (tick {})",
                c.tanks, c.projectiles, c.clouds, c.sparks, c.mines, c.lasers, c.death_rays, tick,
            );
            layer.draw_text(
                &line_entities,
                20.0,
                78.0,
                TextStyle {
                    size_px: 11.2,
                    weight_bold: false,
                    color: Rgba::rgb(0xE2E8F0),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Top,
                },
            );

            // Row 5: WASM/Skin payload size & over-budget frame counts
            let line_payload = format!(
                "原始: WASM {} + 贴图 {:.0}KB({}张) | 掉帧: draw>16.7ms {} · dt>25ms {}",
                wasm_kb, skin_kb, skin_files_loaded, draw_over_16_7ms, raf_over_25ms,
            );
            layer.draw_text(
                &line_payload,
                20.0,
                96.0,
                TextStyle {
                    size_px: 11.0,
                    weight_bold: false,
                    color: Rgba::rgb(0xCBD5E1),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Top,
                },
            );

            // Row 6: 5-minute continuous stability tracker + progress bar
            let line_5m = format!(
                "5分钟稳定性: {:02}:{:02}/05:00 | 1m {} → 5m {} FPS | {}",
                mm, ss, m1_label, m5_label, stab_text
            );
            layer.draw_text(
                &line_5m,
                20.0,
                115.0,
                TextStyle {
                    size_px: 11.2,
                    weight_bold: true,
                    color: stab_color,
                    align: TextAlign::Left,
                    baseline: TextBaseline::Top,
                },
            );

            let bar_w = HUD_CARD_W - 20.0;
            layer.fill_rounded_rect(20.0, 136.0, bar_w, 6.0, 3.0, Rgba::rgba(0x334155, 210));
            if progress > 0.0 {
                layer.fill_rounded_rect(
                    20.0,
                    136.0,
                    (bar_w * progress).max(6.0),
                    6.0,
                    3.0,
                    stab_color,
                );
            }

            // Row 7: Touch/keyboard interactive action pills
            let dpr_btn_label = format!("[D] 切换DPR({:.0}x)", max_dpr);
            draw_action_pill(
                layer,
                BTN_DPR_X,
                BTN_Y,
                BTN_DPR_W,
                BTN_H,
                &dpr_btn_label,
                Rgba::rgba(0x1E293B, 235),
                Rgba::rgba(0x38BDF8, 175),
                Rgba::rgb(0xE0F2FE),
            );
            draw_action_pill(
                layer,
                BTN_RST_X,
                BTN_Y,
                BTN_RST_W,
                BTN_H,
                "[R] 重置计时",
                Rgba::rgba(0x1E293B, 235),
                Rgba::rgba(0x94A3B8, 150),
                Rgba::rgb(0xF1F5F9),
            );
            let (cpy_label, cpy_bg, cpy_border, cpy_fg) = if copy_flashing {
                (
                    "✓ 已复制 JSON",
                    Rgba::rgba(0x14532D, 240),
                    Rgba::rgba(0x4ADE80, 220),
                    Rgba::rgb(0xDCFCE7),
                )
            } else {
                (
                    "[C] 复制JSON报告",
                    Rgba::rgba(0x1E293B, 235),
                    Rgba::rgba(0xA78BFA, 175),
                    Rgba::rgb(0xEDE9FE),
                )
            };
            draw_action_pill(
                layer, BTN_CPY_X, BTN_Y, BTN_CPY_W, BTN_H, cpy_label, cpy_bg, cpy_border, cpy_fg,
            );
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_action_pill(
    layer: &mut dyn Painter,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    bg: Rgba,
    border: Rgba,
    fg: Rgba,
) {
    layer.fill_rounded_rect(x, y, w, h, 6.0, bg);
    layer.stroke_rounded_rect(x, y, w, h, 6.0, border, StrokeStyle::solid(1.0));
    layer.draw_text(
        label,
        x + 0.5 * w,
        y + 0.5 * h,
        TextStyle {
            size_px: 11.2,
            weight_bold: true,
            color: fg,
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

pub(crate) fn boot_bench_shell(canvas_id: &str, search: &str) -> Result<(), JsValue> {
    use std::cell::{OnceCell, RefCell};
    use std::rc::Rc;
    use wasm_bindgen::closure::Closure;
    use web_sys::{Event, EventTarget, KeyboardEvent, MouseEvent, Response, Window};

    install_panic_hook();
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("Missing global Window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("Missing window.document"))?;
    let element = document
        .get_element_by_id(canvas_id)
        .ok_or_else(|| JsValue::from_str(&format!("Canvas #{canvas_id} not found")))?;
    let canvas = element
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| JsValue::from_str(&format!("#{canvas_id} is not an HtmlCanvasElement")))?;

    let mut app = BenchApp::new(canvas_id)?;
    let is_coarse = window
        .match_media("(pointer: coarse) and (hover: none)")
        .ok()
        .flatten()
        .map(|mql| mql.matches())
        .unwrap_or(false);
    if !is_coarse {
        app.set_max_dpr(DPR_CAP_NATIVE_UNCAPPED);
    }

    let mut no_skins = false;
    let query = search.trim().strip_prefix('?').unwrap_or(search.trim());
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, "1"));
        let k = k.trim();
        let v = v.trim();
        if k.eq_ignore_ascii_case("dpr") {
            if let Ok(d) = v.parse::<f32>() {
                if d.is_finite() && d >= 1.0 {
                    app.set_max_dpr(d);
                }
            }
        } else if k.eq_ignore_ascii_case("nohud") {
            app.set_hide_hud(matches!(v, "1" | "true" | "yes" | "on"));
        } else if k.eq_ignore_ascii_case("noskins") {
            no_skins = matches!(v, "1" | "true" | "yes" | "on");
        }
    }

    let app_rc = Rc::new(RefCell::new(app));

    if !no_skins {
        fn fetch_bench_skins(win: Window, base: &'static str, app_rc: Rc<RefCell<BenchApp>>) {
            let paths = default_4399_skin_paths();
            let total = paths.len();
            let done_rc = Rc::new(RefCell::new(0usize));
            for &rel_path in paths {
                let url = format!("{base}/{rel_path}");
                let p = win.fetch_with_str(&url);
                let app_ok = app_rc.clone();
                let done_ok = done_rc.clone();
                let on_resp =
                    Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
                        let finish = |app_f: &Rc<RefCell<BenchApp>>, done_f: &Rc<RefCell<usize>>| {
                            if let Ok(mut d) = done_f.try_borrow_mut() {
                                *d += 1;
                                if *d >= total {
                                    if let Ok(mut a) = app_f.try_borrow_mut() {
                                        a.apply_skin_pack();
                                    }
                                }
                            }
                        };
                        let Ok(resp) = val.dyn_into::<Response>() else {
                            finish(&app_ok, &done_ok);
                            return;
                        };
                        if !resp.ok() {
                            finish(&app_ok, &done_ok);
                            return;
                        }
                        let Ok(buf_p) = resp.array_buffer() else {
                            finish(&app_ok, &done_ok);
                            return;
                        };
                        let app_buf = app_ok.clone();
                        let done_buf = done_ok.clone();
                        let on_buf = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(
                            move |bval: JsValue| {
                                let bytes = js_sys::Uint8Array::new(&bval).to_vec();
                                if let Ok(mut a) = app_buf.try_borrow_mut() {
                                    a.add_skin_asset(rel_path, &bytes);
                                }
                                if let Ok(mut d) = done_buf.try_borrow_mut() {
                                    *d += 1;
                                    if *d >= total {
                                        if let Ok(mut a) = app_buf.try_borrow_mut() {
                                            a.apply_skin_pack();
                                        }
                                    }
                                }
                            },
                        );
                        let app_berr = app_ok.clone();
                        let done_berr = done_ok.clone();
                        let on_berr = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(
                            move |_: JsValue| {
                                if let Ok(mut d) = done_berr.try_borrow_mut() {
                                    *d += 1;
                                    if *d >= total {
                                        if let Ok(mut a) = app_berr.try_borrow_mut() {
                                            a.apply_skin_pack();
                                        }
                                    }
                                }
                            },
                        );
                        let _ = buf_p.then2(&on_buf, &on_berr);
                        on_buf.forget();
                        on_berr.forget();
                    });
                let app_err = app_rc.clone();
                let done_err = done_rc.clone();
                let on_err =
                    Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_: JsValue| {
                        if let Ok(mut d) = done_err.try_borrow_mut() {
                            *d += 1;
                            if *d >= total {
                                if let Ok(mut a) = app_err.try_borrow_mut() {
                                    a.apply_skin_pack();
                                }
                            }
                        }
                    });
                let _ = p.then2(&on_resp, &on_err);
                on_resp.forget();
                on_err.forget();
            }
        }

        let paths = default_4399_skin_paths();
        if let Some(&first) = paths.first() {
            let probe = window.fetch_with_str(&format!("/assets/skins/{first}"));
            let win_ok = window.clone();
            let app_ok = app_rc.clone();
            let on_ok =
                Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
                    let ok = val
                        .dyn_into::<Response>()
                        .map(|r| r.ok())
                        .unwrap_or(false);
                    let base = if ok {
                        "/assets/skins"
                    } else {
                        "/assets/skins/4399_original"
                    };
                    fetch_bench_skins(win_ok.clone(), base, app_ok.clone());
                });
            let win_err = window.clone();
            let app_err = app_rc.clone();
            let on_err =
                Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_: JsValue| {
                    fetch_bench_skins(
                        win_err.clone(),
                        "/assets/skins/4399_original",
                        app_err.clone(),
                    );
                });
            let _ = probe.then2(&on_ok, &on_err);
            on_ok.forget();
            on_err.forget();
        }
    }

    let copy_report = |win: &Window, json: &str| {
        let clip = win.navigator().clipboard();
        let _ = clip.write_text(json);
        web_sys::console::info_1(&JsValue::from_str(&format!("[T6.0 report_json]\n{json}")));
    };

    {
        let app_kd = app_rc.clone();
        let win_kd = window.clone();
        let on_keydown =
            Closure::<dyn FnMut(KeyboardEvent)>::own_assert_unwind_safe(move |ev: KeyboardEvent| {
                if ev.repeat() || ev.ctrl_key() || ev.meta_key() || ev.alt_key() {
                    return;
                }
                let k = ev.key();
                if k.eq_ignore_ascii_case("d") {
                    if let Ok(mut a) = app_kd.try_borrow_mut() {
                        a.toggle_dpr_cap();
                    }
                } else if k.eq_ignore_ascii_case("r") {
                    if let Ok(mut a) = app_kd.try_borrow_mut() {
                        a.reset_stats();
                    }
                } else if k.eq_ignore_ascii_case("h") {
                    if let Ok(mut a) = app_kd.try_borrow_mut() {
                        a.toggle_hud();
                    }
                } else if k.eq_ignore_ascii_case("c") {
                    let json_opt = app_kd.try_borrow_mut().ok().map(|mut a| {
                        a.mark_copied();
                        a.report_json()
                    });
                    if let Some(json) = json_opt {
                        copy_report(&win_kd, &json);
                    }
                }
            });
        let win_et: &EventTarget = window.as_ref();
        win_et.add_event_listener_with_callback("keydown", on_keydown.as_ref().unchecked_ref())?;
        on_keydown.forget();
    }

    {
        let app_ck = app_rc.clone();
        let win_ck = window.clone();
        let canvas_ck = canvas.clone();
        let on_click =
            Closure::<dyn FnMut(MouseEvent)>::own_assert_unwind_safe(move |ev: MouseEvent| {
                let rect = canvas_ck.get_bounding_client_rect();
                let cx = (f64::from(ev.client_x()) - rect.left()) as f32;
                let cy = (f64::from(ev.client_y()) - rect.top()) as f32;
                let json_opt = app_ck.try_borrow_mut().ok().and_then(|mut a| {
                    let action = a.handle_canvas_tap(cx, cy);
                    if action == "copy" {
                        Some(a.report_json())
                    } else {
                        None
                    }
                });
                if let Some(json) = json_opt {
                    copy_report(&win_ck, &json);
                }
            });
        let canvas_et: &EventTarget = canvas.as_ref();
        canvas_et.add_event_listener_with_callback("click", on_click.as_ref().unchecked_ref())?;
        on_click.forget();
    }

    let raf_fn: Rc<OnceCell<js_sys::Function>> = Rc::new(OnceCell::new());
    let raf_active = Rc::new(RefCell::new(false));
    {
        let app_raf = app_rc.clone();
        let win_raf = window.clone();
        let doc_raf = document.clone();
        let canvas_raf = canvas.clone();
        let raf_fn_self = raf_fn.clone();
        let raf_active_self = raf_active.clone();
        let closure = Closure::<dyn FnMut(f64)>::own_assert_unwind_safe(move |now_ms: f64| {
            if doc_raf.hidden() {
                if let Ok(mut act) = raf_active_self.try_borrow_mut() {
                    *act = false;
                }
                if let Ok(mut a) = app_raf.try_borrow_mut() {
                    a.on_visibility_hidden();
                }
                return;
            }
            let css_w = {
                let cw = canvas_raf.client_width();
                if cw > 0 {
                    cw as f32
                } else {
                    win_raf
                        .inner_width()
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(960.0) as f32
                }
            };
            let css_h = {
                let ch = canvas_raf.client_height();
                if ch > 0 {
                    ch as f32
                } else {
                    win_raf
                        .inner_height()
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(640.0) as f32
                }
            };
            let raw_dpr = win_raf.device_pixel_ratio() as f32;
            if let Ok(mut a) = app_raf.try_borrow_mut() {
                let _ = a.frame(now_ms, css_w, css_h, raw_dpr);
            }
            if let Some(f) = raf_fn_self.get() {
                let _ = win_raf.request_animation_frame(f);
            }
        });
        let js_func: js_sys::Function = closure
            .as_js_value()
            .unchecked_ref::<js_sys::Function>()
            .clone();
        let _ = raf_fn.set(js_func);
        closure.forget();
    }

    {
        let app_vis = app_rc.clone();
        let win_vis = window.clone();
        let doc_vis = document.clone();
        let raf_fn_vis = raf_fn.clone();
        let raf_active_vis = raf_active.clone();
        let on_vis = Closure::<dyn FnMut(Event)>::own_assert_unwind_safe(move |_: Event| {
            if doc_vis.hidden() {
                if let Ok(mut a) = app_vis.try_borrow_mut() {
                    a.on_visibility_hidden();
                }
            } else {
                let need_start = raf_active_vis
                    .try_borrow_mut()
                    .map(|mut act| {
                        if !*act {
                            *act = true;
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if need_start {
                    if let Ok(mut a) = app_vis.try_borrow_mut() {
                        a.on_visibility_hidden();
                    }
                    if let Some(f) = raf_fn_vis.get() {
                        let _ = win_vis.request_animation_frame(f);
                    }
                }
            }
        });
        let doc_et: &EventTarget = document.as_ref();
        doc_et.add_event_listener_with_callback(
            "visibilitychange",
            on_vis.as_ref().unchecked_ref(),
        )?;
        on_vis.forget();
    }

    if let Some(f) = raf_fn.get() {
        if let Ok(mut act) = raf_active.try_borrow_mut() {
            *act = true;
        }
        window.request_animation_frame(f)?;
    }
    Ok(())
}

pub(crate) fn boot_vfx_showcase_shell(canvas_id: &str, search: &str) -> Result<(), JsValue> {
    use std::cell::{OnceCell, RefCell};
    use std::rc::Rc;
    use wasm_bindgen::closure::Closure;
    use web_sys::{Event, EventTarget, KeyboardEvent, MouseEvent, Response, Window};

    install_panic_hook();
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("Missing global Window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("Missing window.document"))?;
    let element = document
        .get_element_by_id(canvas_id)
        .ok_or_else(|| JsValue::from_str(&format!("Canvas #{canvas_id} not found")))?;
    let canvas = element
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| JsValue::from_str(&format!("#{canvas_id} is not an HtmlCanvasElement")))?;

    let painter = WebCanvas2dPainter::new(document.clone(), canvas.clone())?;
    let mut showcase = VfxShowcase::new(None);
    let mut max_dpr = DPR_CAP_NATIVE_UNCAPPED;

    let query = search.trim().strip_prefix('?').unwrap_or(search.trim());
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, "1"));
        let k = k.trim();
        let v = v.trim();
        if k.eq_ignore_ascii_case("vfx") {
            if v != "1" && v != "0" {
                if let Some(eff) = ShowcaseEffect::from_query_param(v) {
                    showcase.set_effect(eff);
                }
            }
        } else if k.eq_ignore_ascii_case("effect") || k.eq_ignore_ascii_case("stage") {
            if v == "1" {
                showcase.set_effect(ShowcaseEffect::DeathRay);
            } else if let Some(eff) = ShowcaseEffect::from_query_param(v) {
                showcase.set_effect(eff);
            }
        } else if k.eq_ignore_ascii_case("compare") || k.eq_ignore_ascii_case("split") {
            showcase.set_split_compare(matches!(v, "1" | "true" | "yes" | "on"));
        } else if k.eq_ignore_ascii_case("slow") {
            showcase.set_slow_mo(matches!(v, "1" | "true" | "yes" | "on" | "0.25"));
        } else if k.eq_ignore_ascii_case("speed") && v == "0.25" {
            showcase.set_slow_mo(true);
        } else if k.eq_ignore_ascii_case("paused") {
            showcase.set_paused(matches!(v, "1" | "true" | "yes" | "on"));
        } else if k.eq_ignore_ascii_case("style") {
            if v.eq_ignore_ascii_case("new") || v.eq_ignore_ascii_case("t69") {
                showcase.set_death_ray_style(DeathRayRenderStyle::T69FlashCode);
            } else if v.eq_ignore_ascii_case("old") || v.eq_ignore_ascii_case("2af1767") {
                showcase.set_death_ray_style(DeathRayRenderStyle::Desktop2af1767);
            }
        } else if k.eq_ignore_ascii_case("dpr") {
            if let Ok(d) = v.parse::<f32>() {
                if d.is_finite() && d >= 1.0 {
                    max_dpr = d.clamp(1.0, 8.0);
                }
            }
        }
    }

    struct ShowcaseRuntime {
        painter: WebCanvas2dPainter,
        showcase: VfxShowcase,
        max_dpr: f32,
        last_raf_ms: Option<f64>,
    }

    let rt_rc = Rc::new(RefCell::new(ShowcaseRuntime {
        painter,
        showcase,
        max_dpr,
        last_raf_ms: None,
    }));

    // Load 4399 skin assets in pure Rust.
    {
        fn fetch_showcase_skins(
            win: Window,
            base: &'static str,
            rt_rc: Rc<RefCell<ShowcaseRuntime>>,
        ) {
            let paths = default_4399_skin_paths();
            let total = paths.len();
            let pack_rc = Rc::new(RefCell::new((RawAssetPack::new(), 0usize)));
            for &rel_path in paths {
                let url = format!("{base}/{rel_path}");
                let p = win.fetch_with_str(&url);
                let rt_ok = rt_rc.clone();
                let pack_ok = pack_rc.clone();
                let on_resp =
                    Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
                        let finish = |rt_f: &Rc<RefCell<ShowcaseRuntime>>,
                                      pk_f: &Rc<RefCell<(RawAssetPack, usize)>>| {
                            if let Ok(mut pk) = pk_f.try_borrow_mut() {
                                pk.1 += 1;
                                if pk.1 >= total && !pk.0.is_empty() {
                                    let built = std::mem::take(&mut pk.0);
                                    if let Ok(mut rt) = rt_f.try_borrow_mut() {
                                        rt.painter.clear_sprites();
                                        rt.painter.clear_cached_layers();
                                        rt.showcase.set_skin_pack(Some(built));
                                    }
                                }
                            }
                        };
                        let Ok(resp) = val.dyn_into::<Response>() else {
                            finish(&rt_ok, &pack_ok);
                            return;
                        };
                        if !resp.ok() {
                            finish(&rt_ok, &pack_ok);
                            return;
                        }
                        let Ok(buf_p) = resp.array_buffer() else {
                            finish(&rt_ok, &pack_ok);
                            return;
                        };
                        let rt_buf = rt_ok.clone();
                        let pack_buf = pack_ok.clone();
                        let on_buf = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(
                            move |bval: JsValue| {
                                let bytes = js_sys::Uint8Array::new(&bval).to_vec();
                                if let Ok(mut pk) = pack_buf.try_borrow_mut() {
                                    if !bytes.is_empty() {
                                        pk.0.insert(rel_path, bytes);
                                    }
                                    pk.1 += 1;
                                    if pk.1 >= total && !pk.0.is_empty() {
                                        let built = std::mem::take(&mut pk.0);
                                        if let Ok(mut rt) = rt_buf.try_borrow_mut() {
                                            rt.painter.clear_sprites();
                                            rt.painter.clear_cached_layers();
                                            rt.showcase.set_skin_pack(Some(built));
                                        }
                                    }
                                }
                            },
                        );
                        let rt_berr = rt_ok.clone();
                        let pack_berr = pack_ok.clone();
                        let on_berr = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(
                            move |_: JsValue| {
                                if let Ok(mut pk) = pack_berr.try_borrow_mut() {
                                    pk.1 += 1;
                                    if pk.1 >= total && !pk.0.is_empty() {
                                        let built = std::mem::take(&mut pk.0);
                                        if let Ok(mut rt) = rt_berr.try_borrow_mut() {
                                            rt.painter.clear_sprites();
                                            rt.painter.clear_cached_layers();
                                            rt.showcase.set_skin_pack(Some(built));
                                        }
                                    }
                                }
                            },
                        );
                        let _ = buf_p.then2(&on_buf, &on_berr);
                        on_buf.forget();
                        on_berr.forget();
                    });
                let rt_err = rt_rc.clone();
                let pack_err = pack_rc.clone();
                let on_err =
                    Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_: JsValue| {
                        if let Ok(mut pk) = pack_err.try_borrow_mut() {
                            pk.1 += 1;
                            if pk.1 >= total && !pk.0.is_empty() {
                                let built = std::mem::take(&mut pk.0);
                                if let Ok(mut rt) = rt_err.try_borrow_mut() {
                                    rt.painter.clear_sprites();
                                    rt.painter.clear_cached_layers();
                                    rt.showcase.set_skin_pack(Some(built));
                                }
                            }
                        }
                    });
                let _ = p.then2(&on_resp, &on_err);
                on_resp.forget();
                on_err.forget();
            }
        }

        if let Some(&first) = default_4399_skin_paths().first() {
            let probe = window.fetch_with_str(&format!("/assets/skins/{first}"));
            let win_ok = window.clone();
            let rt_ok = rt_rc.clone();
            let on_ok =
                Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
                    let ok = val
                        .dyn_into::<Response>()
                        .map(|r| r.ok())
                        .unwrap_or(false);
                    let base = if ok {
                        "/assets/skins"
                    } else {
                        "/assets/skins/4399_original"
                    };
                    fetch_showcase_skins(win_ok.clone(), base, rt_ok.clone());
                });
            let win_err = window.clone();
            let rt_err = rt_rc.clone();
            let on_err =
                Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_: JsValue| {
                    fetch_showcase_skins(
                        win_err.clone(),
                        "/assets/skins/4399_original",
                        rt_err.clone(),
                    );
                });
            let _ = probe.then2(&on_ok, &on_err);
            on_ok.forget();
            on_err.forget();
        }
    }

    {
        let rt_kd = rt_rc.clone();
        let on_keydown =
            Closure::<dyn FnMut(KeyboardEvent)>::own_assert_unwind_safe(move |ev: KeyboardEvent| {
                if ev.ctrl_key() || ev.meta_key() || ev.alt_key() {
                    return;
                }
                let k = ev.key();
                if ev.repeat() && k != "." && k != "/" && k != "ArrowRight" {
                    return;
                }
                if let Ok(mut rt) = rt_kd.try_borrow_mut() {
                    if rt.showcase.handle_key(&k) {
                        ev.prevent_default();
                    }
                }
            });
        let win_et: &EventTarget = window.as_ref();
        win_et.add_event_listener_with_callback("keydown", on_keydown.as_ref().unchecked_ref())?;
        on_keydown.forget();
    }

    {
        let rt_ck = rt_rc.clone();
        let canvas_ck = canvas.clone();
        let on_click =
            Closure::<dyn FnMut(MouseEvent)>::own_assert_unwind_safe(move |ev: MouseEvent| {
                let rect = canvas_ck.get_bounding_client_rect();
                let cx = (f64::from(ev.client_x()) - rect.left()) as f32;
                let cy = (f64::from(ev.client_y()) - rect.top()) as f32;
                if let Ok(mut rt) = rt_ck.try_borrow_mut() {
                    let _ = rt.showcase.handle_pointer_down(cx, cy);
                }
            });
        let canvas_et: &EventTarget = canvas.as_ref();
        canvas_et.add_event_listener_with_callback("mousedown", on_click.as_ref().unchecked_ref())?;
        on_click.forget();
    }

    let raf_fn: Rc<OnceCell<js_sys::Function>> = Rc::new(OnceCell::new());
    let raf_active = Rc::new(RefCell::new(false));
    {
        let rt_raf = rt_rc.clone();
        let win_raf = window.clone();
        let doc_raf = document.clone();
        let canvas_raf = canvas.clone();
        let raf_fn_self = raf_fn.clone();
        let raf_active_self = raf_active.clone();
        let closure = Closure::<dyn FnMut(f64)>::own_assert_unwind_safe(move |now_ms: f64| {
            if doc_raf.hidden() {
                if let Ok(mut act) = raf_active_self.try_borrow_mut() {
                    *act = false;
                }
                if let Ok(mut rt) = rt_raf.try_borrow_mut() {
                    rt.last_raf_ms = None;
                }
                return;
            }
            let css_w = {
                let cw = canvas_raf.client_width();
                if cw > 0 {
                    cw as f32
                } else {
                    win_raf
                        .inner_width()
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(1280.0) as f32
                }
            };
            let css_h = {
                let ch = canvas_raf.client_height();
                if ch > 0 {
                    ch as f32
                } else {
                    win_raf
                        .inner_height()
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(720.0) as f32
                }
            };
            let raw_dpr = (win_raf.device_pixel_ratio() as f32).max(1.0);
            if let Ok(mut rt) = rt_raf.try_borrow_mut() {
                let dt = rt
                    .last_raf_ms
                    .map(|prev| (now_ms - prev).max(0.0))
                    .unwrap_or(0.0);
                rt.last_raf_ms = Some(now_ms);
                rt.showcase.advance_ms(dt);
                let vp = Viewport::compute(css_w, css_h, raw_dpr, rt.max_dpr);
                rt.painter
                    .ensure_backing_size(vp.backing_width, vp.backing_height);
                let ShowcaseRuntime {
                    ref mut painter,
                    ref mut showcase,
                    ..
                } = *rt;
                showcase.render(painter, vp);
            }
            if let Some(f) = raf_fn_self.get() {
                let _ = win_raf.request_animation_frame(f);
            }
        });
        let js_func: js_sys::Function = closure
            .as_js_value()
            .unchecked_ref::<js_sys::Function>()
            .clone();
        let _ = raf_fn.set(js_func);
        closure.forget();
    }

    {
        let rt_vis = rt_rc.clone();
        let win_vis = window.clone();
        let doc_vis = document.clone();
        let raf_fn_vis = raf_fn.clone();
        let raf_active_vis = raf_active.clone();
        let on_vis = Closure::<dyn FnMut(Event)>::own_assert_unwind_safe(move |_: Event| {
            if doc_vis.hidden() {
                if let Ok(mut rt) = rt_vis.try_borrow_mut() {
                    rt.last_raf_ms = None;
                }
            } else {
                let need_start = raf_active_vis
                    .try_borrow_mut()
                    .map(|mut act| {
                        if !*act {
                            *act = true;
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if need_start {
                    if let Ok(mut rt) = rt_vis.try_borrow_mut() {
                        rt.last_raf_ms = None;
                    }
                    if let Some(f) = raf_fn_vis.get() {
                        let _ = win_vis.request_animation_frame(f);
                    }
                }
            }
        });
        let doc_et: &EventTarget = document.as_ref();
        doc_et.add_event_listener_with_callback(
            "visibilitychange",
            on_vis.as_ref().unchecked_ref(),
        )?;
        on_vis.forget();
    }

    if let Some(f) = raf_fn.get() {
        if let Ok(mut act) = raf_active.try_borrow_mut() {
            *act = true;
        }
        window.request_animation_frame(f)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_body_bytes_count_unique_paths_and_honor_explicit_override() {
        let mut pack = RawAssetPack::new();
        pack.insert("a", vec![0; 17]);
        pack.insert("b", vec![0; 91]);
        assert_eq!(skin_totals(&pack,None), (2,108));
        pack.insert("b", vec![0; 91]);
        assert_eq!(skin_totals(&pack,None), (2,108));
        pack.insert("a", vec![0; 30]);
        assert_eq!(skin_totals(&pack,Some(9)), (2,9));
        assert_eq!(skin_totals(&pack,None), (2,121));
    }

    #[test]
    fn rolling_stats_and_five_minute_buckets_accumulate_accurately() {
        let mut stats = BenchStats::new();
        stats.record_frame(1.5, None);
        // Simulate Minute 1: 3600 frames at 16.6667ms (60s @ 60 FPS)
        for _ in 0..3600 {
            stats.record_frame(1.8, Some(1000.0 / 60.0));
        }
        // Simulate Minutes 2..=5: 4 * 3600 frames at 16.6667ms
        for _ in 0..(4 * 3600) {
            stats.record_frame(2.1, Some(1000.0 / 60.0));
        }

        let summary = stats.compute_rolling_summary();
        assert_eq!(summary.sample_count, ROLLING_WINDOW);
        assert!((summary.fps - 60.0).abs() < 0.05);
        assert!((summary.draw_avg_ms - 2.1).abs() < 0.01);
        assert!(stats.elapsed_sec() >= 299.9);
        assert!((stats.minute_buckets[0].avg_fps() - 60.0).abs() < 0.05);
        assert!((stats.minute_buckets[4].avg_fps() - 60.0).abs() < 0.05);
        assert!(stats.five_min_no_drop_pass());
    }

    #[test]
    fn paths_json_escapes_valid_array() {
        let json = build_paths_json(&["tank/hull.png", "effects/spark\"1.png"]);
        assert_eq!(json, "[\"tank/hull.png\",\"effects/spark\\\"1.png\"]");
    }

    #[test]
    fn evaluate_verdict_checks_60hz_and_120hz_budgets() {
        let mut stats = BenchStats::new();
        stats.record_frame(2.4, None);
        for i in 0..300 {
            let draw = if i % 15 == 0 { 5.8 } else { 2.4 };
            stats.record_frame(draw, Some(1000.0 / 120.0));
        }
        let rolling = stats.compute_rolling_summary();
        let v120 = evaluate_verdict(&rolling, false);
        assert!(v120.fps_60_pass);
        assert!(v120.fps_120_pass);
        assert!(v120.desktop_draw_le_4ms_pass);
        assert!(!v120.desktop_p95_le_4ms_pass);
        assert!(v120.mobile_draw_le_8ms_pass);
        assert!(v120.mobile_p95_le_8ms_pass);
        assert!(v120.full_120hz_budget_pass);
        assert!(!v120.five_min_no_drop_pass);

        let over_p95 = RollingSummary {
            sample_count: 300,
            fps: 118.5,
            raf_avg_ms: 8.44,
            draw_avg_ms: 3.5,
            draw_p50_ms: 3.1,
            draw_p95_ms: 6.9,
            draw_p99_ms: 7.4,
            draw_max_ms: 8.1,
        };
        let v_over = evaluate_verdict(&over_p95, true);
        assert!(v_over.fps_120_pass);
        assert!(!v_over.full_120hz_budget_pass);
        assert!(v_over.five_min_no_drop_pass);
    }
}
