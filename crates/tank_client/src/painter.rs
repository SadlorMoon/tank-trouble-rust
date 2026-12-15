//! Platform-independent 2D drawing contract shared by `WebCanvas2dPainter` (`tank_web`)
//! and the offline CLI `TinySkiaPainter` (`examples/render_png.rs`).

use tank_core::config::{HEIGHTTOBOTTOM, MOVIEHEIGHT, MOVIEWIDTH};

pub const STAGE_WIDTH: f32 = MOVIEWIDTH as f32;
pub const STAGE_HEIGHT: f32 = MOVIEHEIGHT as f32;
pub const ARENA_HEIGHT: f32 = (MOVIEHEIGHT - HEIGHTTOBOTTOM) as f32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const WHITE: Self = Self::rgb(0xFFFFFF);
    pub const BLACK: Self = Self::rgb(0x000000);
    pub const TRANSPARENT: Self = Self { r: 0, g: 0, b: 0, a: 0 };

    #[inline]
    pub const fn rgb(rgb: u32) -> Self {
        Self::rgba(rgb, 255)
    }

    #[inline]
    #[allow(clippy::self_named_constructors)]
    pub const fn rgba(rgb: u32, a: u8) -> Self {
        Self {
            r: ((rgb >> 16) & 0xFF) as u8,
            g: ((rgb >> 8) & 0xFF) as u8,
            b: (rgb & 0xFF) as u8,
            a,
        }
    }

    #[inline]
    pub fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    #[inline]
    pub fn scale_alpha(self, factor: f32) -> Self {
        let scaled = (f32::from(self.a) * factor.clamp(0.0, 1.0)).round() as u8;
        Self { a: scaled, ..self }
    }
}

/// 2D affine matrix matching Canvas 2D `setTransform(a, b, c, d, e, f)`
/// and `tiny_skia::Transform::from_row(a, b, c, d, e, f)`:
/// `x' = a * x + c * y + e`
/// `y' = b * x + d * y + f`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine2d {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Default for Affine2d {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine2d {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    #[inline]
    pub const fn from_row(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> Self {
        Self { a, b, c, d, e, f }
    }

    #[inline]
    pub const fn translate(tx: f32, ty: f32) -> Self {
        Self::from_row(1.0, 0.0, 0.0, 1.0, tx, ty)
    }

    #[inline]
    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self::from_row(sx, 0.0, 0.0, sy, 0.0, 0.0)
    }

    #[inline]
    pub fn rotate_rad(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self::from_row(c, s, -s, c, 0.0, 0.0)
    }

    #[inline]
    pub fn rotate_deg(deg: f32) -> Self {
        Self::rotate_rad(deg.to_radians())
    }

    /// Equivalent to `tiny_skia::Transform::pre_concat`: `self * pre`
    /// (applies `pre` to local coordinates first, then `self`).
    #[inline]
    pub fn pre_concat(self, pre: Self) -> Self {
        Self {
            a: self.a * pre.a + self.c * pre.b,
            b: self.b * pre.a + self.d * pre.b,
            c: self.a * pre.c + self.c * pre.d,
            d: self.b * pre.c + self.d * pre.d,
            e: self.a * pre.e + self.c * pre.f + self.e,
            f: self.b * pre.e + self.d * pre.f + self.f,
        }
    }

    /// Equivalent to `tiny_skia::Transform::post_concat`: `post * self`
    /// (applies `self` first, then `post`).
    #[inline]
    pub fn post_concat(self, post: Self) -> Self {
        post.pre_concat(self)
    }

    #[inline]
    pub fn post_translate(self, tx: f32, ty: f32) -> Self {
        self.post_concat(Self::translate(tx, ty))
    }

    #[inline]
    pub fn post_scale(self, sx: f32, sy: f32) -> Self {
        self.post_concat(Self::scale(sx, sy))
    }

    #[inline]
    pub fn post_rotate_deg(self, deg: f32) -> Self {
        self.post_concat(Self::rotate_deg(deg))
    }

    #[inline]
    pub fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    pub fn invert(self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() <= 1e-8 {
            return None;
        }
        let inv_det = 1.0 / det;
        let a = self.d * inv_det;
        let b = -self.b * inv_det;
        let c = -self.c * inv_det;
        let d = self.a * inv_det;
        let e = -(a * self.e + c * self.f);
        let f = -(b * self.e + d * self.f);
        Some(Self { a, b, c, d, e, f })
    }
}

/// Flash's root is 712×490. Its 692×480 game coordinate system starts at (10, 10)
/// within that root; the simulation dimensions themselves must never be changed to fit the window.
const FLASH_ROOT_WIDTH: f32 = STAGE_WIDTH + 20.0;
const FLASH_ROOT_HEIGHT: f32 = STAGE_HEIGHT + 10.0;
pub(crate) const FLASH_INSET: f32 = 10.0;

/// Shared letterbox/DPR transform for drawing *and* pointer inversion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub css_width: f32,
    pub css_height: f32,
    pub dpr: f32,
    pub backing_width: u32,
    pub backing_height: u32,
    pub stage_scale: f32,
    pub stage_offset_x: f32,
    pub stage_offset_y: f32,
    /// Battle presentation: player columns on both sides and the maze fitted to the
    /// space between them, without top or bottom strips. `classic()` restores the
    /// original 4399 letterboxed stage with its bottom scoreboard.
    pub side_panels: bool,
    /// On-screen touch controls (css centre x, centre y, radius). Player cards keep clear
    /// of any that sit over a side column; empty when no touch controls are shown.
    pub touch_controls: [Option<(f32, f32, f32)>; 2],
}

impl Viewport {
    pub fn compute(css_width: f32, css_height: f32, raw_dpr: f32, max_dpr: f32) -> Self {
        let css_w = css_width.max(1.0);
        let css_h = css_height.max(1.0);
        let dpr = raw_dpr.clamp(1.0, max_dpr.max(1.0));
        let backing_width = (css_w * dpr).round().max(1.0) as u32;
        let backing_height = (css_h * dpr).round().max(1.0) as u32;
        let bw = backing_width as f32;
        let bh = backing_height as f32;
        let stage_scale = (bw / FLASH_ROOT_WIDTH).min(bh / FLASH_ROOT_HEIGHT);
        let stage_offset_x = 0.5 * (bw - FLASH_ROOT_WIDTH * stage_scale) + FLASH_INSET * stage_scale;
        let stage_offset_y = 0.5 * (bh - FLASH_ROOT_HEIGHT * stage_scale) + FLASH_INSET * stage_scale;
        Self {
            css_width: css_w,
            css_height: css_h,
            dpr,
            backing_width,
            backing_height,
            stage_scale,
            stage_offset_x,
            stage_offset_y,
            side_panels: true,
            touch_controls: [None, None],
        }
    }

    /// The original 4399 stage: maze inside the 692x400 field, scoreboard below.
    #[must_use]
    pub fn classic(mut self) -> Self {
        self.side_panels = false;
        self
    }

    pub fn from_backing_pixels(backing_width: u32, backing_height: u32) -> Self {
        Self::compute(
            backing_width.max(1) as f32,
            backing_height.max(1) as f32,
            1.0,
            1.0,
        )
    }

    #[inline]
    pub fn stage_to_backing(&self) -> Affine2d {
        Affine2d::from_row(
            self.stage_scale,
            0.0,
            0.0,
            self.stage_scale,
            self.stage_offset_x,
            self.stage_offset_y,
        )
    }

    /// Battle-screen text size in CSS pixels, chosen for a 1080p recording: `px_1080` on a
    /// screen 1080 CSS px high, growing and shrinking with the screen height, never under
    /// `min_px` (phones). The same text then takes the same share of every video frame.
    #[inline]
    pub fn video_px(&self, px_1080: f32, min_px: f32) -> f32 {
        (px_1080 * self.css_height / 1080.0).max(min_px)
    }

    /// Maps pointer `clientX` / `clientY` (relative to canvas top-left in CSS pixels) to `692x480` stage coordinates.
    #[inline]
    pub fn css_to_stage(&self, css_x: f32, css_y: f32) -> (f32, f32) {
        let bx = css_x * self.dpr;
        let by = css_y * self.dpr;
        (
            (bx - self.stage_offset_x) / self.stage_scale,
            (by - self.stage_offset_y) / self.stage_scale,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineCapStyle {
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineJoinStyle {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeStyle {
    pub width: f32,
    pub cap: LineCapStyle,
    pub join: LineJoinStyle,
}

impl StrokeStyle {
    #[inline]
    pub const fn solid(width: f32) -> Self {
        Self {
            width,
            cap: LineCapStyle::Butt,
            join: LineJoinStyle::Miter,
        }
    }

    #[inline]
    pub const fn round(width: f32) -> Self {
        Self {
            width,
            cap: LineCapStyle::Round,
            join: LineJoinStyle::Round,
        }
    }

    #[inline]
    pub const fn square(width: f32) -> Self {
        Self {
            width,
            cap: LineCapStyle::Square,
            join: LineJoinStyle::Miter,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Rgba,
}

/// Straight (unpremultiplied) RGBA8 bitmap (`len == width * height * 4`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitmapRgba {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl BitmapRgba {
    pub fn new(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if width == 0 || height == 0 || data.len() != expected {
            return None;
        }
        Some(Self { width, height, data })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpriteId(pub u32);

/// A rectangle in a sprite's own pixels, or on the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteRegion {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerKey {
    pub slot: u8,
    pub content_hash: u64,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextBaseline {
    Alphabetic,
    Middle,
    Top,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size_px: f32,
    pub weight_bold: bool,
    pub color: Rgba,
    pub align: TextAlign,
    pub baseline: TextBaseline,
}

pub trait Painter {
    fn size_px(&self) -> (u32, u32);
    fn clear(&mut self, color: Rgba);
    fn save(&mut self);
    fn restore(&mut self);
    fn set_transform(&mut self, xf: Affine2d);
    fn clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32);

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba);
    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba, stroke: StrokeStyle);
    fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba);
    #[allow(clippy::too_many_arguments)]
    fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: Rgba,
        stroke: StrokeStyle,
    );

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: Rgba);
    #[allow(clippy::too_many_arguments)]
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
    );
    #[allow(clippy::too_many_arguments)]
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
        let _ = (grad_cx, grad_cy, grad_r);
        if let Some(stop) = stops.last().or_else(|| stops.first()) {
            self.fill_circle(cx, cy, r, stop.color);
        }
    }
    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, color: Rgba, stroke: StrokeStyle);

    fn stroke_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: Rgba,
        stroke: StrokeStyle,
    );
    fn stroke_polyline(
        &mut self,
        points: &[(f32, f32)],
        closed: bool,
        color: Rgba,
        stroke: StrokeStyle,
    );
    #[allow(clippy::too_many_arguments)]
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
        let _ = (x0, y0, x1, y1);
        if let Some(first) = stops.first() {
            self.stroke_polyline(points, closed, first.color, stroke);
        }
    }
    fn fill_polygon(&mut self, points: &[(f32, f32)], color: Rgba);
    fn fill_path(&mut self, cmds: &[PathCmd], color: Rgba);
    fn fill_path_radial_gradient(
        &mut self,
        cmds: &[PathCmd],
        grad_cx: f32,
        grad_cy: f32,
        grad_r: f32,
        stops: &[GradientStop],
    ) {
        let _ = (grad_cx, grad_cy, grad_r);
        if let Some(first) = stops.iter().find(|s| s.color.a > 0).or_else(|| stops.first()) {
            self.fill_path(cmds, first.color);
        }
    }
    fn stroke_path(&mut self, cmds: &[PathCmd], color: Rgba, stroke: StrokeStyle);

    fn register_sprite(&mut self, id: SpriteId, bitmap: &BitmapRgba);
    fn has_sprite(&self, id: SpriteId) -> bool;
    /// Frees a sprite that will not be drawn again. Painters that keep nothing ignore it.
    fn release_sprite(&mut self, id: SpriteId) {
        let _ = id;
    }
    /// Draws the `src` part of a `sprite_w` × `sprite_h` sprite into `dst`. The default
    /// clips to `dst` and draws the whole sprite; painters that can crop do it directly.
    fn draw_sprite_region(
        &mut self,
        id: SpriteId,
        sprite_size: (f32, f32),
        src: SpriteRegion,
        dst: SpriteRegion,
        alpha: f32,
    ) {
        if src.w <= 0.0 || src.h <= 0.0 {
            return;
        }
        let (kx, ky) = (dst.w / src.w, dst.h / src.h);
        self.save();
        self.clip_rect(dst.x, dst.y, dst.w, dst.h);
        self.draw_sprite(
            id,
            dst.x - src.x * kx,
            dst.y - src.y * ky,
            sprite_size.0 * kx,
            sprite_size.1 * ky,
            alpha,
        );
        self.restore();
    }
    fn draw_sprite(
        &mut self,
        id: SpriteId,
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        alpha: f32,
    );

    /// Renders `build` once into an offscreen surface of `(key.width, key.height)` whenever `key`
    /// changes for `key.slot`, then blits the cached surface in identity/device pixel space at `(dst_x, dst_y)`.
    fn draw_cached_layer(
        &mut self,
        key: LayerKey,
        dst_x: f32,
        dst_y: f32,
        build: &mut dyn FnMut(&mut dyn Painter),
    );

    fn measure_text(&mut self, text: &str, size_px: f32, weight_bold: bool) -> f32;
    fn draw_text(&mut self, text: &str, x: f32, y: f32, style: TextStyle);
}
