//! Hardware-accelerated HTML5 Canvas 2D implementation of `tank_client::painter::Painter`.
//!
//! Designed for cross-browser compatibility (iOS Safari, Android Chrome, macOS Retina,
//! Windows WebView2 / Edge / Chrome / Firefox):
//! - Uses detached `HtmlCanvasElement` surfaces (never `OffscreenCanvas`) for sprite and
//!   static layer caches so all iOS Safari versions work reliably.
//! - Uploads each `BitmapRgba` via `putImageData` once at registration time; per-frame
//!   `draw_sprite` uses `drawImage` only (0 `putImageData` calls per frame).
//! - Caches `measureText` widths in a two-level map for zero-allocation cache hits.
//! - Tracks Canvas 2D state (`fillStyle`, `strokeStyle`, `globalAlpha`, `lineWidth`,
//!   `lineCap`, `lineJoin`, `font`, `textAlign`, `textBaseline`, `transform`) across
//!   `save()` / `restore()` to minimize WASM↔JS boundary crossings without color bleed.

use std::collections::HashMap;
use std::f64::consts::TAU;

use tank_client::painter::{
    Affine2d, BitmapRgba, GradientStop, LayerKey, LineCapStyle, LineJoinStyle, Painter, PathCmd,
    Rgba, SpriteId, SpriteRegion, StrokeStyle, TextAlign, TextBaseline, TextStyle,
};
use wasm_bindgen::{Clamped, JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, Document, HtmlCanvasElement, ImageData};

pub const SYSTEM_FONT_STACK: &str =
    "system-ui, -apple-system, \"PingFang SC\", \"Microsoft YaHei\", \"Noto Sans CJK SC\", sans-serif";

const MAX_TEXT_CACHE_ENTRIES: usize = 2048;
const MAX_FONT_CSS_CACHE_ENTRIES: usize = 128;
const DENSE_SPRITE_CAP: usize = 4096;
const VFX_SPRITE_BASE: u32 = 0x8000_0000;
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FillPaintState {
    Unknown,
    Solid(Rgba),
    Gradient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct FontKey {
    size_tenths: u32,
    weight_bold: bool,
}

impl FontKey {
    #[inline]
    fn new(size_px: f32, weight_bold: bool) -> Self {
        let clamped = if size_px.is_finite() {
            size_px.clamp(1.0, 512.0)
        } else {
            12.0
        };
        let size_tenths = (clamped * 10.0).round().max(10.0) as u32;
        Self {
            size_tenths,
            weight_bold,
        }
    }

    fn to_css_font_string(self) -> String {
        let weight = if self.weight_bold { "700" } else { "400" };
        let whole = self.size_tenths / 10;
        let tenth = self.size_tenths % 10;
        if tenth == 0 {
            format!("{weight} {whole}px {SYSTEM_FONT_STACK}")
        } else {
            format!("{weight} {whole}.{tenth}px {SYSTEM_FONT_STACK}")
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AffineBits {
    a: u32,
    b: u32,
    c: u32,
    d: u32,
    e: u32,
    f: u32,
}

impl AffineBits {
    #[inline]
    fn from_affine(xf: Affine2d) -> Self {
        Self {
            a: xf.a.to_bits(),
            b: xf.b.to_bits(),
            c: xf.c.to_bits(),
            d: xf.d.to_bits(),
            e: xf.e.to_bits(),
            f: xf.f.to_bits(),
        }
    }

    #[inline]
    fn to_affine(self) -> Affine2d {
        Affine2d {
            a: f32::from_bits(self.a),
            b: f32::from_bits(self.b),
            c: f32::from_bits(self.c),
            d: f32::from_bits(self.d),
            e: f32::from_bits(self.e),
            f: f32::from_bits(self.f),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct TrackedState {
    fill_paint: FillPaintState,
    stroke_rgba: Option<Rgba>,
    global_alpha_bits: Option<u32>,
    line_width_bits: Option<u32>,
    line_cap: Option<LineCapStyle>,
    line_join: Option<LineJoinStyle>,
    font_key: Option<FontKey>,
    text_align: Option<TextAlign>,
    text_baseline: Option<TextBaseline>,
    transform: Option<AffineBits>,
}

impl TrackedState {
    #[inline]
    const fn unknown() -> Self {
        Self {
            fill_paint: FillPaintState::Unknown,
            stroke_rgba: None,
            global_alpha_bits: None,
            line_width_bits: None,
            line_cap: None,
            line_join: None,
            font_key: None,
            text_align: None,
            text_baseline: None,
            transform: None,
        }
    }
}

struct CachedLayerSurface {
    key: Option<LayerKey>,
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
}

/// Two-segment O(1) dense lookup table for skin sprites (`0..4096`) and procedural VFX/bullet
/// sprites (`0x8000_0000..0x8000_1000`), with a `HashMap` fallback for any out-of-range IDs.
struct DenseSpriteTable<T> {
    skin_sprites: Vec<Option<T>>,
    vfx_sprites: Vec<Option<T>>,
    overflow_sprites: HashMap<SpriteId, T>,
}

impl<T> DenseSpriteTable<T> {
    fn new() -> Self {
        Self {
            skin_sprites: Vec::with_capacity(256),
            vfx_sprites: Vec::with_capacity(128),
            overflow_sprites: HashMap::new(),
        }
    }

    #[inline]
    fn get(&self, id: SpriteId) -> Option<&T> {
        let raw = id.0;
        if (raw as usize) < DENSE_SPRITE_CAP {
            return self.skin_sprites.get(raw as usize).and_then(Option::as_ref);
        }
        if raw >= VFX_SPRITE_BASE {
            let vfx_idx = (raw - VFX_SPRITE_BASE) as usize;
            if vfx_idx < DENSE_SPRITE_CAP {
                return self.vfx_sprites.get(vfx_idx).and_then(Option::as_ref);
            }
        }
        self.overflow_sprites.get(&id)
    }

    fn insert(&mut self, id: SpriteId, value: T) {
        let raw = id.0;
        if (raw as usize) < DENSE_SPRITE_CAP {
            let idx = raw as usize;
            if self.skin_sprites.len() <= idx {
                self.skin_sprites.resize_with(idx + 1, || None);
            }
            self.skin_sprites[idx] = Some(value);
            return;
        }
        if raw >= VFX_SPRITE_BASE {
            let idx = (raw - VFX_SPRITE_BASE) as usize;
            if idx < DENSE_SPRITE_CAP {
                if self.vfx_sprites.len() <= idx {
                    self.vfx_sprites.resize_with(idx + 1, || None);
                }
                self.vfx_sprites[idx] = Some(value);
                return;
            }
        }
        self.overflow_sprites.insert(id, value);
    }

    fn remove(&mut self, id: SpriteId) -> Option<T> {
        let raw = id.0;
        if (raw as usize) < DENSE_SPRITE_CAP {
            return self.skin_sprites.get_mut(raw as usize).and_then(Option::take);
        }
        if raw >= VFX_SPRITE_BASE {
            let idx = (raw - VFX_SPRITE_BASE) as usize;
            if idx < DENSE_SPRITE_CAP {
                return self.vfx_sprites.get_mut(idx).and_then(Option::take);
            }
        }
        self.overflow_sprites.remove(&id)
    }

    fn clear(&mut self) {
        self.skin_sprites.clear();
        self.vfx_sprites.clear();
        self.overflow_sprites.clear();
    }
}

/// Stack-allocated CSS color formatter (`#rrggbb` for opaque colors, `rgba(...)` for translucent).
pub(crate) struct ColorStrBuf {
    buf: [u8; 40],
    len: usize,
}

impl ColorStrBuf {
    #[inline]
    pub(crate) fn new() -> Self {
        Self {
            buf: [0u8; 40],
            len: 0,
        }
    }

    pub(crate) fn format_rgba(&mut self, c: Rgba) -> &str {
        if c.a == 255 {
            self.buf[0] = b'#';
            self.buf[1] = HEX_DIGITS[usize::from(c.r >> 4)];
            self.buf[2] = HEX_DIGITS[usize::from(c.r & 0x0F)];
            self.buf[3] = HEX_DIGITS[usize::from(c.g >> 4)];
            self.buf[4] = HEX_DIGITS[usize::from(c.g & 0x0F)];
            self.buf[5] = HEX_DIGITS[usize::from(c.b >> 4)];
            self.buf[6] = HEX_DIGITS[usize::from(c.b & 0x0F)];
            self.len = 7;
            return std::str::from_utf8(&self.buf[..7]).unwrap_or("#000000");
        }
        if c.a == 0 {
            return "rgba(0,0,0,0)";
        }
        self.len = 0;
        let alpha = f32::from(c.a) / 255.0;
        let _ = core::fmt::Write::write_fmt(
            self,
            format_args!("rgba({},{},{},{:.4})", c.r, c.g, c.b, alpha),
        );
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("rgba(0,0,0,1)")
    }
}

impl core::fmt::Write for ColorStrBuf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let rem = self.buf.len().saturating_sub(self.len);
        if bytes.len() > rem {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

pub struct WebCanvas2dPainter {
    document: Document,
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    backing_width: u32,
    backing_height: u32,
    state: TrackedState,
    state_stack: Vec<TrackedState>,
    sprites: DenseSpriteTable<HtmlCanvasElement>,
    layers: HashMap<u8, CachedLayerSurface>,
    measure_ctx: CanvasRenderingContext2d,
    measure_font_key: Option<FontKey>,
    font_css_cache: HashMap<FontKey, String>,
    text_width_cache: HashMap<FontKey, HashMap<String, f32>>,
    text_width_entries: usize,
}

impl WebCanvas2dPainter {
    pub fn new(document: Document, canvas: HtmlCanvasElement) -> Result<Self, JsValue> {
        let ctx = Self::get_2d_context(&canvas)?;
        let (_measure_canvas, measure_ctx) =
            Self::create_detached_canvas_and_ctx(&document, 1, 1)?;
        let backing_width = canvas.width().max(1);
        let backing_height = canvas.height().max(1);
        if canvas.width() != backing_width {
            canvas.set_width(backing_width);
        }
        if canvas.height() != backing_height {
            canvas.set_height(backing_height);
        }
        Ok(Self {
            document,
            canvas,
            ctx,
            backing_width,
            backing_height,
            state: TrackedState::unknown(),
            state_stack: Vec::with_capacity(16),
            sprites: DenseSpriteTable::new(),
            layers: HashMap::with_capacity(16),
            measure_ctx,
            measure_font_key: None,
            font_css_cache: HashMap::with_capacity(32),
            text_width_cache: HashMap::with_capacity(32),
            text_width_entries: 0,
        })
    }

    /// Resizes the main `<canvas>` backing buffer only when dimensions actually change,
    /// avoiding unnecessary context resets per frame.
    pub fn ensure_backing_size(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.backing_width != w
            || self.backing_height != h
            || self.canvas.width() != w
            || self.canvas.height() != h
        {
            self.canvas.set_width(w);
            self.canvas.set_height(h);
            self.backing_width = w;
            self.backing_height = h;
            self.reset_tracked_state();
        }
    }

    /// Clears cached sprite surfaces so newly applied skin packs re-upload cleanly.
    pub fn clear_sprites(&mut self) {
        self.sprites.clear();
    }

    #[inline]
    fn get_sprite(&self, id: SpriteId) -> Option<&HtmlCanvasElement> {
        self.sprites.get(id)
    }

    #[inline]
    fn insert_sprite(&mut self, id: SpriteId, canvas: HtmlCanvasElement) {
        self.sprites.insert(id, canvas);
    }

    /// Blits a cached offscreen layer in device-pixel identity space without `ctx.save()` /
    /// `ctx.restore()`, avoiding redundant WASM→JS state stack calls across multiple layers.
    #[inline]
    fn blit_layer_in_identity(&mut self, layer_canvas: &HtmlCanvasElement, dst_x: f32, dst_y: f32) {
        let prev_xf = self.state.transform;
        self.set_transform(Affine2d::IDENTITY);
        Self::apply_global_alpha(&self.ctx, &mut self.state, 1.0);
        let _ = self.ctx.draw_image_with_html_canvas_element(
            layer_canvas,
            f64::from(dst_x),
            f64::from(dst_y),
        );
        let id_bits = AffineBits::from_affine(Affine2d::IDENTITY);
        if let Some(bits) = prev_xf {
            if bits != id_bits {
                self.set_transform(bits.to_affine());
            }
        }
    }

    /// Clears cached offscreen static layers.
    pub fn clear_cached_layers(&mut self) {
        self.layers.clear();
    }

    #[inline]
    fn reset_tracked_state(&mut self) {
        self.state = TrackedState::unknown();
        self.state_stack.clear();
    }

    fn get_2d_context(canvas: &HtmlCanvasElement) -> Result<CanvasRenderingContext2d, JsValue> {
        let obj = canvas
            .get_context("2d")?
            .ok_or_else(|| JsValue::from_str("Canvas 2D context returned null"))?;
        obj.dyn_into::<CanvasRenderingContext2d>()
            .map_err(|_| JsValue::from_str("Failed to cast object to CanvasRenderingContext2d"))
    }

    fn create_detached_canvas_and_ctx(
        document: &Document,
        width: u32,
        height: u32,
    ) -> Result<(HtmlCanvasElement, CanvasRenderingContext2d), JsValue> {
        let el = document.create_element("canvas")?;
        let canvas = el
            .dyn_into::<HtmlCanvasElement>()
            .map_err(|_| JsValue::from_str("Failed to cast element to HtmlCanvasElement"))?;
        canvas.set_width(width.max(1));
        canvas.set_height(height.max(1));
        let ctx = Self::get_2d_context(&canvas)?;
        Ok((canvas, ctx))
    }

    #[inline]
    fn apply_global_alpha(ctx: &CanvasRenderingContext2d, state: &mut TrackedState, alpha: f32) {
        let clamped = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let bits = clamped.to_bits();
        if state.global_alpha_bits != Some(bits) {
            ctx.set_global_alpha(f64::from(clamped));
            state.global_alpha_bits = Some(bits);
        }
    }

    #[inline]
    fn prepare_solid_fill(&mut self, color: Rgba) {
        Self::apply_global_alpha(&self.ctx, &mut self.state, 1.0);
        if self.state.fill_paint != FillPaintState::Solid(color) {
            let mut buf = ColorStrBuf::new();
            self.ctx.set_fill_style_str(buf.format_rgba(color));
            self.state.fill_paint = FillPaintState::Solid(color);
        }
    }

    #[inline]
    fn prepare_stroke_geometry(&mut self, stroke: StrokeStyle) {
        let width = if stroke.width.is_finite() {
            stroke.width.max(0.0)
        } else {
            1.0
        };
        let width_bits = width.to_bits();
        if self.state.line_width_bits != Some(width_bits) {
            self.ctx.set_line_width(f64::from(width));
            self.state.line_width_bits = Some(width_bits);
        }
        if self.state.line_cap != Some(stroke.cap) {
            let cap_str = match stroke.cap {
                LineCapStyle::Butt => "butt",
                LineCapStyle::Round => "round",
                LineCapStyle::Square => "square",
            };
            self.ctx.set_line_cap(cap_str);
            self.state.line_cap = Some(stroke.cap);
        }
        if self.state.line_join != Some(stroke.join) {
            let join_str = match stroke.join {
                LineJoinStyle::Miter => "miter",
                LineJoinStyle::Round => "round",
                LineJoinStyle::Bevel => "bevel",
            };
            self.ctx.set_line_join(join_str);
            self.state.line_join = Some(stroke.join);
        }
    }

    #[inline]
    fn prepare_stroke(&mut self, color: Rgba, stroke: StrokeStyle) {
        Self::apply_global_alpha(&self.ctx, &mut self.state, 1.0);
        if self.state.stroke_rgba != Some(color) {
            let mut buf = ColorStrBuf::new();
            self.ctx.set_stroke_style_str(buf.format_rgba(color));
            self.state.stroke_rgba = Some(color);
        }
        self.prepare_stroke_geometry(stroke);
    }

    fn populate_canvas_gradient(gradient: &web_sys::CanvasGradient, stops: &[GradientStop]) {
        let mut buf = ColorStrBuf::new();
        let mut prev = 0.0_f32;
        for stop in stops {
            let raw = if stop.offset.is_finite() {
                stop.offset.clamp(0.0, 1.0)
            } else {
                prev
            };
            let offset = raw.max(prev);
            prev = offset;
            let _ = gradient.add_color_stop(offset, buf.format_rgba(stop.color));
        }
    }

    fn ensure_font_css(&mut self, key: FontKey) -> &str {
        if !self.font_css_cache.contains_key(&key) {
            if self.font_css_cache.len() >= MAX_FONT_CSS_CACHE_ENTRIES {
                self.font_css_cache.clear();
            }
            self.font_css_cache.insert(key, key.to_css_font_string());
        }
        self.font_css_cache
            .get(&key)
            .map(String::as_str)
            .unwrap_or("400 12px sans-serif")
    }

    fn apply_font(&mut self, key: FontKey) {
        if self.state.font_key != Some(key) {
            if !self.font_css_cache.contains_key(&key) {
                if self.font_css_cache.len() >= MAX_FONT_CSS_CACHE_ENTRIES {
                    self.font_css_cache.clear();
                }
                self.font_css_cache.insert(key, key.to_css_font_string());
            }
            if let Some(css) = self.font_css_cache.get(&key) {
                self.ctx.set_font(css);
                self.state.font_key = Some(key);
            }
        }
    }

    #[inline]
    fn apply_text_align(&mut self, align: TextAlign) {
        if self.state.text_align != Some(align) {
            let s = match align {
                TextAlign::Left => "left",
                TextAlign::Center => "center",
                TextAlign::Right => "right",
            };
            self.ctx.set_text_align(s);
            self.state.text_align = Some(align);
        }
    }

    #[inline]
    fn apply_text_baseline(&mut self, baseline: TextBaseline) {
        if self.state.text_baseline != Some(baseline) {
            let s = match baseline {
                TextBaseline::Alphabetic => "alphabetic",
                TextBaseline::Middle => "middle",
                TextBaseline::Top => "top",
            };
            self.ctx.set_text_baseline(s);
            self.state.text_baseline = Some(baseline);
        }
    }

    /// Traces a rounded rectangle using universal `moveTo` + `lineTo` + `arcTo` commands
    /// (avoiding `ctx.roundRect`, which is unavailable on iOS < 16 Safari).
    fn trace_rounded_rect_path(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        let r = radius.clamp(0.0, 0.5 * w.min(h));
        let (x, y, w, h, r) = (
            f64::from(x),
            f64::from(y),
            f64::from(w),
            f64::from(h),
            f64::from(r),
        );
        self.ctx.begin_path();
        self.ctx.move_to(x + r, y);
        self.ctx.line_to(x + w - r, y);
        let _ = self.ctx.arc_to(x + w, y, x + w, y + r, r);
        self.ctx.line_to(x + w, y + h - r);
        let _ = self.ctx.arc_to(x + w, y + h, x + w - r, y + h, r);
        self.ctx.line_to(x + r, y + h);
        let _ = self.ctx.arc_to(x, y + h, x, y + h - r, r);
        self.ctx.line_to(x, y + r);
        let _ = self.ctx.arc_to(x, y, x + r, y, r);
        self.ctx.close_path();
    }

    fn trace_path_cmds(&self, cmds: &[PathCmd]) {
        self.ctx.begin_path();
        for &cmd in cmds {
            match cmd {
                PathCmd::MoveTo(x, y) => self.ctx.move_to(f64::from(x), f64::from(y)),
                PathCmd::LineTo(x, y) => self.ctx.line_to(f64::from(x), f64::from(y)),
                PathCmd::QuadTo(cx, cy, x, y) => {
                    self.ctx.quadratic_curve_to(
                        f64::from(cx),
                        f64::from(cy),
                        f64::from(x),
                        f64::from(y),
                    );
                }
                PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    self.ctx.bezier_curve_to(
                        f64::from(c1x),
                        f64::from(c1y),
                        f64::from(c2x),
                        f64::from(c2y),
                        f64::from(x),
                        f64::from(y),
                    );
                }
                PathCmd::Close => self.ctx.close_path(),
            }
        }
    }
}

impl Painter for WebCanvas2dPainter {
    #[inline]
    fn size_px(&self) -> (u32, u32) {
        (self.backing_width, self.backing_height)
    }

    fn clear(&mut self, color: Rgba) {
        let w = f64::from(self.backing_width);
        let h = f64::from(self.backing_height);
        self.ctx.save();
        let _ = self.ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        if color.a == 0 {
            self.ctx.clear_rect(0.0, 0.0, w, h);
        } else {
            if color.a < 255 {
                self.ctx.clear_rect(0.0, 0.0, w, h);
            }
            self.ctx.set_global_alpha(1.0);
            let mut buf = ColorStrBuf::new();
            self.ctx.set_fill_style_str(buf.format_rgba(color));
            self.ctx.fill_rect(0.0, 0.0, w, h);
        }
        self.ctx.restore();
    }

    #[inline]
    fn save(&mut self) {
        self.ctx.save();
        self.state_stack.push(self.state);
    }

    #[inline]
    fn restore(&mut self) {
        self.ctx.restore();
        self.state = self
            .state_stack
            .pop()
            .unwrap_or_else(TrackedState::unknown);
    }

    #[inline]
    fn set_transform(&mut self, xf: Affine2d) {
        if !(xf.a.is_finite()
            && xf.b.is_finite()
            && xf.c.is_finite()
            && xf.d.is_finite()
            && xf.e.is_finite()
            && xf.f.is_finite())
        {
            return;
        }
        let bits = AffineBits::from_affine(xf);
        if self.state.transform != Some(bits) {
            let _ = self.ctx.set_transform(
                f64::from(xf.a),
                f64::from(xf.b),
                f64::from(xf.c),
                f64::from(xf.d),
                f64::from(xf.e),
                f64::from(xf.f),
            );
            self.state.transform = Some(bits);
        }
    }

    fn clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let cw = w.max(0.0);
        let ch = h.max(0.0);
        self.ctx.begin_path();
        self.ctx
            .rect(f64::from(x), f64::from(y), f64::from(cw), f64::from(ch));
        self.ctx.clip();
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        if color.a == 0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        self.prepare_solid_fill(color);
        self.ctx
            .fill_rect(f64::from(x), f64::from(y), f64::from(w), f64::from(h));
    }

    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba, stroke: StrokeStyle) {
        if color.a == 0 || stroke.width <= 0.0 || w < 0.0 || h < 0.0 {
            return;
        }
        self.prepare_stroke(color, stroke);
        self.ctx
            .stroke_rect(f64::from(x), f64::from(y), f64::from(w), f64::from(h));
    }

    fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
        if color.a == 0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if radius <= 0.001 {
            self.fill_rect(x, y, w, h, color);
            return;
        }
        self.prepare_solid_fill(color);
        self.trace_rounded_rect_path(x, y, w, h, radius);
        self.ctx.fill();
    }

    fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: Rgba,
        stroke: StrokeStyle,
    ) {
        if color.a == 0 || stroke.width <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if radius <= 0.001 {
            self.stroke_rect(x, y, w, h, color, stroke);
            return;
        }
        self.prepare_stroke(color, stroke);
        self.trace_rounded_rect_path(x, y, w, h, radius);
        self.ctx.stroke();
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: Rgba) {
        if color.a == 0 || r <= 0.0 {
            return;
        }
        self.prepare_solid_fill(color);
        self.ctx.begin_path();
        let _ = self
            .ctx
            .arc(f64::from(cx), f64::from(cy), f64::from(r), 0.0, TAU);
        self.ctx.fill();
    }

    fn fill_circle_linear_gradient(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        stops: &[GradientStop],
    ) {
        if r <= 0.0 || stops.is_empty() {
            return;
        }
        if stops.len() == 1 {
            self.fill_circle(cx, cy, r, stops[0].color);
            return;
        }
        Self::apply_global_alpha(&self.ctx, &mut self.state, 1.0);
        let gradient = self.ctx.create_linear_gradient(
            f64::from(x0),
            f64::from(y0),
            f64::from(x1),
            f64::from(y1),
        );
        Self::populate_canvas_gradient(&gradient, stops);
        self.ctx.set_fill_style_canvas_gradient(&gradient);
        self.state.fill_paint = FillPaintState::Gradient;
        self.ctx.begin_path();
        let _ = self
            .ctx
            .arc(f64::from(cx), f64::from(cy), f64::from(r), 0.0, TAU);
        self.ctx.fill();
    }

    fn fill_circle_radial_gradient(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        grad_cx: f32,
        grad_cy: f32,
        grad_r: f32,
        stops: &[GradientStop],
    ) {
        if r <= 0.0 || stops.is_empty() {
            return;
        }
        if stops.len() == 1 || !grad_r.is_finite() || grad_r <= 1e-4 {
            if let Some(stop) = stops.last() {
                self.fill_circle(cx, cy, r, stop.color);
            }
            return;
        }
        if stops.iter().all(|s| s.color.a == 0) {
            return;
        }
        let Ok(gradient) = self.ctx.create_radial_gradient(
            f64::from(grad_cx),
            f64::from(grad_cy),
            0.0,
            f64::from(grad_cx),
            f64::from(grad_cy),
            f64::from(grad_r),
        ) else {
            return;
        };
        Self::apply_global_alpha(&self.ctx, &mut self.state, 1.0);
        Self::populate_canvas_gradient(&gradient, stops);
        self.ctx.set_fill_style_canvas_gradient(&gradient);
        self.state.fill_paint = FillPaintState::Gradient;
        self.ctx.begin_path();
        let _ = self
            .ctx
            .arc(f64::from(cx), f64::from(cy), f64::from(r), 0.0, TAU);
        self.ctx.fill();
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, color: Rgba, stroke: StrokeStyle) {
        if color.a == 0 || stroke.width <= 0.0 || r <= 0.0 {
            return;
        }
        self.prepare_stroke(color, stroke);
        self.ctx.begin_path();
        let _ = self
            .ctx
            .arc(f64::from(cx), f64::from(cy), f64::from(r), 0.0, TAU);
        self.ctx.stroke();
    }

    fn stroke_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: Rgba,
        stroke: StrokeStyle,
    ) {
        if color.a == 0 || stroke.width <= 0.0 {
            return;
        }
        self.prepare_stroke(color, stroke);
        self.ctx.begin_path();
        self.ctx.move_to(f64::from(x0), f64::from(y0));
        self.ctx.line_to(f64::from(x1), f64::from(y1));
        self.ctx.stroke();
    }

    fn stroke_polyline(
        &mut self,
        points: &[(f32, f32)],
        closed: bool,
        color: Rgba,
        stroke: StrokeStyle,
    ) {
        if color.a == 0 || stroke.width <= 0.0 || points.len() < 2 {
            return;
        }
        self.prepare_stroke(color, stroke);
        self.ctx.begin_path();
        self.ctx
            .move_to(f64::from(points[0].0), f64::from(points[0].1));
        for &(px, py) in &points[1..] {
            self.ctx.line_to(f64::from(px), f64::from(py));
        }
        if closed {
            self.ctx.close_path();
        }
        self.ctx.stroke();
    }

    fn stroke_polyline_linear_gradient(
        &mut self,
        points: &[(f32, f32)],
        closed: bool,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        stops: &[GradientStop],
        stroke: StrokeStyle,
    ) {
        if stroke.width <= 0.0 || points.len() < 2 || stops.is_empty() {
            return;
        }
        if stops.len() == 1 || ((x1 - x0).abs() <= 1e-4 && (y1 - y0).abs() <= 1e-4) {
            self.stroke_polyline(points, closed, stops[0].color, stroke);
            return;
        }
        if stops.iter().all(|s| s.color.a == 0) {
            return;
        }
        Self::apply_global_alpha(&self.ctx, &mut self.state, 1.0);
        self.prepare_stroke_geometry(stroke);
        let gradient = self.ctx.create_linear_gradient(
            f64::from(x0),
            f64::from(y0),
            f64::from(x1),
            f64::from(y1),
        );
        Self::populate_canvas_gradient(&gradient, stops);
        self.ctx.set_stroke_style_canvas_gradient(&gradient);
        self.state.stroke_rgba = None;
        self.ctx.begin_path();
        self.ctx
            .move_to(f64::from(points[0].0), f64::from(points[0].1));
        for &(px, py) in &points[1..] {
            self.ctx.line_to(f64::from(px), f64::from(py));
        }
        if closed {
            self.ctx.close_path();
        }
        self.ctx.stroke();
    }

    fn fill_polygon(&mut self, points: &[(f32, f32)], color: Rgba) {
        if color.a == 0 || points.len() < 3 {
            return;
        }
        self.prepare_solid_fill(color);
        self.ctx.begin_path();
        self.ctx
            .move_to(f64::from(points[0].0), f64::from(points[0].1));
        for &(px, py) in &points[1..] {
            self.ctx.line_to(f64::from(px), f64::from(py));
        }
        self.ctx.close_path();
        self.ctx.fill();
    }

    fn fill_path(&mut self, cmds: &[PathCmd], color: Rgba) {
        if color.a == 0 || cmds.is_empty() {
            return;
        }
        self.prepare_solid_fill(color);
        self.trace_path_cmds(cmds);
        self.ctx.fill();
    }

    fn fill_path_radial_gradient(
        &mut self,
        cmds: &[PathCmd],
        grad_cx: f32,
        grad_cy: f32,
        grad_r: f32,
        stops: &[GradientStop],
    ) {
        if cmds.is_empty() || stops.is_empty() {
            return;
        }
        if stops.len() == 1 || !grad_r.is_finite() || grad_r <= 1e-4 {
            if let Some(stop) = stops.last() {
                self.fill_path(cmds, stop.color);
            }
            return;
        }
        if stops.iter().all(|s| s.color.a == 0) {
            return;
        }
        let Ok(gradient) = self.ctx.create_radial_gradient(
            f64::from(grad_cx),
            f64::from(grad_cy),
            0.0,
            f64::from(grad_cx),
            f64::from(grad_cy),
            f64::from(grad_r),
        ) else {
            return;
        };
        Self::apply_global_alpha(&self.ctx, &mut self.state, 1.0);
        Self::populate_canvas_gradient(&gradient, stops);
        self.ctx.set_fill_style_canvas_gradient(&gradient);
        self.state.fill_paint = FillPaintState::Gradient;
        self.trace_path_cmds(cmds);
        self.ctx.fill();
    }

    fn stroke_path(&mut self, cmds: &[PathCmd], color: Rgba, stroke: StrokeStyle) {
        if color.a == 0 || stroke.width <= 0.0 || cmds.is_empty() {
            return;
        }
        self.prepare_stroke(color, stroke);
        self.trace_path_cmds(cmds);
        self.ctx.stroke();
    }

    fn register_sprite(&mut self, id: SpriteId, bitmap: &BitmapRgba) {
        if bitmap.width == 0 || bitmap.height == 0 {
            return;
        }
        let Some(expected_len) = (bitmap.width as usize)
            .checked_mul(bitmap.height as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return;
        };
        if bitmap.data.len() != expected_len {
            return;
        }

        let Ok(image_data) = ImageData::new_with_u8_clamped_array_and_sh(
            Clamped(bitmap.data.as_slice()),
            bitmap.width,
            bitmap.height,
        ) else {
            return;
        };

        if let Some(existing_canvas) = self.get_sprite(id) {
            if existing_canvas.width() != bitmap.width {
                existing_canvas.set_width(bitmap.width);
            }
            if existing_canvas.height() != bitmap.height {
                existing_canvas.set_height(bitmap.height);
            }
            if let Ok(sprite_ctx) = Self::get_2d_context(existing_canvas) {
                sprite_ctx.clear_rect(
                    0.0,
                    0.0,
                    f64::from(bitmap.width),
                    f64::from(bitmap.height),
                );
                let _ = sprite_ctx.put_image_data(&image_data, 0.0, 0.0);
                return;
            }
        }

        let Ok((sprite_canvas, sprite_ctx)) =
            Self::create_detached_canvas_and_ctx(&self.document, bitmap.width, bitmap.height)
        else {
            return;
        };
        let _ = sprite_ctx.put_image_data(&image_data, 0.0, 0.0);
        self.insert_sprite(id, sprite_canvas);
    }

    #[inline]
    fn has_sprite(&self, id: SpriteId) -> bool {
        self.get_sprite(id).is_some()
    }

    fn draw_sprite(
        &mut self,
        id: SpriteId,
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        alpha: f32,
    ) {
        let clamped_alpha = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if clamped_alpha <= 0.0 || dst_w <= 0.0 || dst_h <= 0.0 {
            return;
        }
        let Some(sprite_canvas) = self.sprites.get(id) else {
            return;
        };
        let quantized_alpha = if clamped_alpha >= 0.996 {
            1.0
        } else {
            (clamped_alpha * 128.0).round() / 128.0
        };
        if quantized_alpha <= 0.0 {
            return;
        }
        Self::apply_global_alpha(&self.ctx, &mut self.state, quantized_alpha);
        let _ = self.ctx.draw_image_with_html_canvas_element_and_dw_and_dh(
            sprite_canvas,
            f64::from(dst_x),
            f64::from(dst_y),
            f64::from(dst_w),
            f64::from(dst_h),
        );
    }

    fn release_sprite(&mut self, id: SpriteId) {
        if let Some(canvas) = self.sprites.remove(id) {
            // Shrinking the canvas lets the browser free its pixels at once.
            canvas.set_width(0);
            canvas.set_height(0);
        }
    }

    fn draw_sprite_region(
        &mut self,
        id: SpriteId,
        _sprite_size: (f32, f32),
        src: SpriteRegion,
        dst: SpriteRegion,
        alpha: f32,
    ) {
        let clamped_alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 0.0 };
        if clamped_alpha <= 0.0 || dst.w <= 0.0 || dst.h <= 0.0 || src.w <= 0.0 || src.h <= 0.0 {
            return;
        }
        let Some(sprite_canvas) = self.sprites.get(id) else {
            return;
        };
        let quantized_alpha = if clamped_alpha >= 0.996 {
            1.0
        } else {
            (clamped_alpha * 128.0).round() / 128.0
        };
        Self::apply_global_alpha(&self.ctx, &mut self.state, quantized_alpha);
        let _ = self.ctx.draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
            sprite_canvas,
            f64::from(src.x),
            f64::from(src.y),
            f64::from(src.w),
            f64::from(src.h),
            f64::from(dst.x),
            f64::from(dst.y),
            f64::from(dst.w),
            f64::from(dst.h),
        );
    }

    fn draw_cached_layer(
        &mut self,
        key: LayerKey,
        dst_x: f32,
        dst_y: f32,
        build: &mut dyn FnMut(&mut dyn Painter),
    ) {
        if key.width == 0 || key.height == 0 {
            return;
        }

        // Fast path: layer cache hit (0 ctx.save/restore, 0 redundant setTransform/globalAlpha).
        let cached_canvas = self.layers.get(&key.slot).and_then(|surface| {
            if surface.key == Some(key) {
                Some(surface.canvas.clone())
            } else {
                None
            }
        });
        if let Some(layer_canvas) = cached_canvas {
            self.blit_layer_in_identity(&layer_canvas, dst_x, dst_y);
            return;
        }

        // Cache miss: allocate or resize the slot's detached canvas and rebuild once.
        let mut surface = match self.layers.remove(&key.slot) {
            Some(existing) => existing,
            None => {
                let Ok((canvas, ctx)) =
                    Self::create_detached_canvas_and_ctx(&self.document, key.width, key.height)
                else {
                    return;
                };
                CachedLayerSurface {
                    key: None,
                    canvas,
                    ctx,
                }
            }
        };

        if surface.canvas.width() != key.width {
            surface.canvas.set_width(key.width);
        }
        if surface.canvas.height() != key.height {
            surface.canvas.set_height(key.height);
        }
        surface.ctx.save();
        let _ = surface.ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        surface
            .ctx
            .clear_rect(0.0, 0.0, f64::from(key.width), f64::from(key.height));
        surface.ctx.restore();

        let main_canvas = std::mem::replace(&mut self.canvas, surface.canvas.clone());
        let main_ctx = std::mem::replace(&mut self.ctx, surface.ctx.clone());
        let main_w = std::mem::replace(&mut self.backing_width, key.width);
        let main_h = std::mem::replace(&mut self.backing_height, key.height);
        let main_state = std::mem::replace(&mut self.state, TrackedState::unknown());
        let main_stack = std::mem::take(&mut self.state_stack);

        build(self);

        while self.state_stack.pop().is_some() {
            self.ctx.restore();
        }

        surface.canvas = std::mem::replace(&mut self.canvas, main_canvas);
        surface.ctx = std::mem::replace(&mut self.ctx, main_ctx);
        self.backing_width = main_w;
        self.backing_height = main_h;
        self.state = main_state;
        self.state_stack = main_stack;
        surface.key = Some(key);

        self.blit_layer_in_identity(&surface.canvas, dst_x, dst_y);
        self.layers.insert(key.slot, surface);
    }

    fn measure_text(&mut self, text: &str, size_px: f32, weight_bold: bool) -> f32 {
        if text.is_empty() || !size_px.is_finite() || size_px <= 0.0 {
            return 0.0;
        }
        let font_key = FontKey::new(size_px, weight_bold);
        if let Some(&cached) = self
            .text_width_cache
            .get(&font_key)
            .and_then(|bucket| bucket.get(text))
        {
            return cached;
        }

        if self.text_width_entries >= MAX_TEXT_CACHE_ENTRIES {
            self.text_width_cache.clear();
            self.text_width_entries = 0;
        }

        if self.measure_font_key != Some(font_key) {
            let css = self.ensure_font_css(font_key).to_owned();
            self.measure_ctx.set_font(&css);
            self.measure_font_key = Some(font_key);
        }

        let measured = match self.measure_ctx.measure_text(text) {
            Ok(metrics) => {
                let w = metrics.width() as f32;
                if w.is_finite() && w >= 0.0 {
                    w
                } else {
                    0.0
                }
            }
            Err(_) => (text.chars().count() as f32) * (font_key.size_tenths as f32 * 0.1) * 0.6,
        };

        self.text_width_cache
            .entry(font_key)
            .or_default()
            .insert(text.to_owned(), measured);
        self.text_width_entries += 1;
        measured
    }

    fn draw_text(&mut self, text: &str, x: f32, y: f32, style: TextStyle) {
        if text.is_empty()
            || style.color.a == 0
            || !style.size_px.is_finite()
            || style.size_px <= 0.0
        {
            return;
        }
        self.prepare_solid_fill(style.color);
        let font_key = FontKey::new(style.size_px, style.weight_bold);
        self.apply_font(font_key);
        self.apply_text_align(style.align);
        self.apply_text_baseline(style.baseline);
        let _ = self.ctx.fill_text(text, f64::from(x), f64::from(y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_formatter_formats_opaque_hex_and_translucent_rgba() {
        let mut buf = ColorStrBuf::new();
        assert_eq!(buf.format_rgba(Rgba::rgb(0xFF800A)), "#ff800a");
        assert_eq!(buf.format_rgba(Rgba::TRANSPARENT), "rgba(0,0,0,0)");
        let semi = buf.format_rgba(Rgba::rgba(0x102030, 128));
        assert!(semi.starts_with("rgba(16,32,48,0.50"));
    }

    #[test]
    fn font_key_quantizes_tenths_and_formats_css() {
        let k1 = FontKey::new(14.0, true);
        assert!(k1.to_css_font_string().starts_with("700 14px system-ui"));
        let k2 = FontKey::new(13.5, false);
        assert!(k2.to_css_font_string().starts_with("400 13.5px system-ui"));
    }

    #[test]
    fn dense_sprite_table_routes_skin_vfx_and_overflow_ids() {
        let mut table = DenseSpriteTable::new();
        table.insert(SpriteId(1), 101_u32);
        table.insert(SpriteId(4095), 102_u32);
        table.insert(SpriteId(VFX_SPRITE_BASE), 201_u32);
        table.insert(SpriteId(VFX_SPRITE_BASE + 512), 202_u32);
        table.insert(SpriteId(99_999), 301_u32);
        table.insert(SpriteId(VFX_SPRITE_BASE + 5000), 302_u32);

        assert_eq!(table.get(SpriteId(1)), Some(&101));
        assert_eq!(table.get(SpriteId(4095)), Some(&102));
        assert_eq!(table.get(SpriteId(VFX_SPRITE_BASE)), Some(&201));
        assert_eq!(table.get(SpriteId(VFX_SPRITE_BASE + 512)), Some(&202));
        assert_eq!(table.get(SpriteId(99_999)), Some(&301));
        assert_eq!(table.get(SpriteId(VFX_SPRITE_BASE + 5000)), Some(&302));
        assert_eq!(table.get(SpriteId(2)), None);
        assert_eq!(table.overflow_sprites.len(), 2);

        let xf = Affine2d::from_row(1.5, -0.25, 0.25, 1.5, 42.0, -18.5);
        assert_eq!(AffineBits::from_affine(xf).to_affine(), xf);

        table.clear();
        assert_eq!(table.get(SpriteId(1)), None);
        assert_eq!(table.get(SpriteId(VFX_SPRITE_BASE)), None);
        assert_eq!(table.get(SpriteId(99_999)), None);
    }
}
