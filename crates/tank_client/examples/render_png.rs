//! Offline CLI headless PNG self-inspection tool (`TinySkiaPainter: Painter`).
//!
//! Renders `BusyBenchHarness` (8 tanks, 4 teams, full 4399 skin compositing + pre-baked VFX +
//! bottom score HUD + overhead Chinese nameplates) to a high-DPI PNG image using `tiny-skia`
//! and `ttf-parser`.
//!
//! Usage:
//!   cargo run -p tank_client --example render_png -- [options]
//!
//! Options:
//!   --out <path>       Output PNG path (default: target/busy_scene_4399.png)
//!   --width <u32>      Backing image width in pixels (default: 1384)
//!   --height <u32>     Backing image height in pixels (default: 960)
//!   --ticks <u32>      Additional 25 Hz ticks to advance after warmup (default: 60)
//!   --alpha <f32>      Sub-tick interpolation alpha in 0.0..=1.0 (default: 0.5)
//!   --skin-dir <path>  Override skin directory (default: auto-detect local_assets/skins/4399_original)
//!   --no-skin          Disable PNG skin pack to inspect pure vector fallback rendering

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use tank_client::painter::{
    Affine2d, BitmapRgba, GradientStop, LayerKey, LineCapStyle, LineJoinStyle, Painter, PathCmd,
    Rgba, SpriteId, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
};
use tank_client::{BusyBenchHarness, RawAssetPack};
use tiny_skia::{
    BlendMode, Color, ColorU8, FillRule, FilterQuality, LineCap, LineJoin, LinearGradient, Mask,
    Paint, Path as SkiaPath, PathBuilder, Pixmap, PixmapPaint, Point, Rect, SpreadMode, Stroke,
    Transform,
};

struct CliArgs {
    out_path: PathBuf,
    width: u32,
    height: u32,
    ticks: u32,
    alpha: f32,
    skin_dir: Option<PathBuf>,
    no_skin: bool,
}

fn print_usage() {
    eprintln!(
        "Usage: render_png [--out <path>] [--width <u32>] [--height <u32>] [--ticks <u32>] [--alpha <f32>] [--skin-dir <path>] [--no-skin]"
    );
}

fn parse_cli_args() -> Result<CliArgs, String> {
    let mut out_path = PathBuf::from("target/busy_scene_4399.png");
    let mut width = 1384u32;
    let mut height = 960u32;
    let mut ticks = 60u32;
    let mut alpha = 0.5_f32;
    let mut skin_dir = None;
    let mut no_skin = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                std::process::exit(0);
            }
            "--out" => {
                let val = args.next().ok_or("--out requires a path value")?;
                out_path = PathBuf::from(val);
            }
            "--width" => {
                let val = args.next().ok_or("--width requires a u32 value")?;
                width = val
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --width: {val}"))?
                    .max(64);
            }
            "--height" => {
                let val = args.next().ok_or("--height requires a u32 value")?;
                height = val
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --height: {val}"))?
                    .max(64);
            }
            "--ticks" => {
                let val = args.next().ok_or("--ticks requires a u32 value")?;
                ticks = val
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --ticks: {val}"))?;
            }
            "--alpha" => {
                let val = args.next().ok_or("--alpha requires an f32 value")?;
                alpha = val
                    .parse::<f32>()
                    .map_err(|_| format!("invalid --alpha: {val}"))?
                    .clamp(0.0, 1.0);
            }
            "--skin-dir" => {
                let val = args.next().ok_or("--skin-dir requires a directory path")?;
                skin_dir = Some(PathBuf::from(val));
            }
            "--no-skin" => {
                no_skin = true;
            }
            other => {
                return Err(format!("unknown CLI flag: {other}"));
            }
        }
    }

    Ok(CliArgs {
        out_path,
        width,
        height,
        ticks,
        alpha,
        skin_dir,
        no_skin,
    })
}

fn auto_locate_skin_dir(explicit: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(dir) = explicit {
        return dir.is_dir().then_some(dir);
    }
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let candidates = [
        PathBuf::from("local_assets/skins/4399_original"),
        manifest_dir.join("../../local_assets/skins/4399_original"),
        PathBuf::from("tank-trouble-rust/local_assets/skins/4399_original"),
    ];
    candidates.into_iter().find(|p| p.is_dir())
}

// --- System CJK + ASCII Font Discovery & Outline Cache (`ttf-parser` 0.25) ---

#[derive(Clone)]
struct FontBinary {
    bytes: Arc<[u8]>,
    face_index: u32,
    units_per_em: f32,
    ascender_em: f32,
    descender_em: f32,
    native_bold: bool,
}

#[derive(Clone)]
struct CachedGlyph {
    advance_em: f32,
    cmds_em: Vec<PathCmd>,
    native_bold: bool,
    has_outline: bool,
}

struct EmOutlineCollector {
    inv_upem: f32,
    cmds: Vec<PathCmd>,
}

impl ttf_parser::OutlineBuilder for EmOutlineCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cmds
            .push(PathCmd::MoveTo(x * self.inv_upem, -y * self.inv_upem));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.cmds
            .push(PathCmd::LineTo(x * self.inv_upem, -y * self.inv_upem));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let s = self.inv_upem;
        self.cmds
            .push(PathCmd::QuadTo(x1 * s, -y1 * s, x * s, -y * s));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let s = self.inv_upem;
        self.cmds.push(PathCmd::CubicTo(
            x1 * s,
            -y1 * s,
            x2 * s,
            -y2 * s,
            x * s,
            -y * s,
        ));
    }

    fn close(&mut self) {
        self.cmds.push(PathCmd::Close);
    }
}

struct FontSystem {
    regular: Option<FontBinary>,
    bold: Option<FontBinary>,
    font_label: String,
    cache: HashMap<(bool, char), CachedGlyph>,
}

impl FontSystem {
    fn detect_system_fonts() -> Self {
        let mut windir_fonts = Vec::new();
        if let Ok(windir) = std::env::var("WINDIR") {
            let base = PathBuf::from(windir).join("Fonts");
            windir_fonts.push(base);
        }
        windir_fonts.push(PathBuf::from(r"C:\Windows\Fonts"));

        let mut regular_candidates: Vec<PathBuf> = Vec::new();
        let mut bold_candidates: Vec<PathBuf> = Vec::new();

        for base in &windir_fonts {
            bold_candidates.push(base.join("msyhbd.ttc"));
            bold_candidates.push(base.join("msyhbd.ttf"));
            bold_candidates.push(base.join("simhei.ttf"));
            bold_candidates.push(base.join("Dengb.ttf"));

            regular_candidates.push(base.join("msyh.ttc"));
            regular_candidates.push(base.join("msyh.ttf"));
            regular_candidates.push(base.join("simhei.ttf"));
            regular_candidates.push(base.join("simsun.ttc"));
            regular_candidates.push(base.join("Deng.ttf"));
        }

        // Linux Noto Sans CJK / WenQuanYi / DejaVu fallbacks
        for p in [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Bold.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Bold.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ] {
            bold_candidates.push(PathBuf::from(p));
        }
        for p in [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ] {
            regular_candidates.push(PathBuf::from(p));
        }

        // macOS PingFang / Hiragino / Arial Unicode fallbacks
        for p in [
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/STHeiti Medium.ttc",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        ] {
            bold_candidates.push(PathBuf::from(p));
            regular_candidates.push(PathBuf::from(p));
        }

        let mut loaded_label = String::from("builtin-vector-fallback");
        let regular = Self::load_first_matching(&regular_candidates, false, &mut loaded_label);
        let mut bold_label = String::new();
        let bold = Self::load_first_matching(&bold_candidates, true, &mut bold_label)
            .or_else(|| regular.clone());
        if regular.is_none() && !bold_label.is_empty() {
            loaded_label = bold_label;
        }

        Self {
            regular,
            bold,
            font_label: loaded_label,
            cache: HashMap::with_capacity(128),
        }
    }

    fn load_first_matching(
        paths: &[PathBuf],
        prefer_bold: bool,
        out_label: &mut String,
    ) -> Option<FontBinary> {
        // First pass: require CJK coverage ('红' and '0') so Chinese tank nameplates render natively.
        for path in paths {
            if let Some(bin) = Self::try_parse_font_file(path, prefer_bold, true) {
                *out_label = path.display().to_string();
                return Some(bin);
            }
        }
        // Second pass: accept ASCII-capable system font if no CJK font exists on host.
        for path in paths {
            if let Some(bin) = Self::try_parse_font_file(path, prefer_bold, false) {
                *out_label = path.display().to_string();
                return Some(bin);
            }
        }
        None
    }

    fn try_parse_font_file(
        path: &Path,
        prefer_bold: bool,
        require_cjk: bool,
    ) -> Option<FontBinary> {
        if !path.is_file() {
            return None;
        }
        let raw = std::fs::read(path).ok()?;
        let arc: Arc<[u8]> = Arc::from(raw);
        let mut best: Option<FontBinary> = None;

        for idx in 0..8u32 {
            let Ok(face) = ttf_parser::Face::parse(&arc, idx) else {
                break;
            };
            let upem = f32::from(face.units_per_em().max(16));
            let has_digit = face.glyph_index('0').is_some();
            let has_cjk = face.glyph_index('红').is_some() && face.glyph_index('锋').is_some();
            if !has_digit || (require_cjk && !has_cjk) {
                continue;
            }
            let cand = FontBinary {
                bytes: Arc::clone(&arc),
                face_index: idx,
                units_per_em: upem,
                ascender_em: f32::from(face.ascender()) / upem,
                descender_em: f32::from(face.descender()) / upem,
                native_bold: face.is_bold(),
            };
            if cand.native_bold == prefer_bold {
                return Some(cand);
            }
            if best.is_none() {
                best = Some(cand);
            }
        }
        best
    }

    fn metrics_em(&self, weight_bold: bool) -> (f32, f32) {
        let selected = if weight_bold {
            self.bold.as_ref().or(self.regular.as_ref())
        } else {
            self.regular.as_ref().or(self.bold.as_ref())
        };
        if let Some(font) = selected {
            (font.ascender_em, font.descender_em)
        } else {
            (0.80, -0.20)
        }
    }

    fn glyph(&mut self, ch: char, weight_bold: bool) -> CachedGlyph {
        if let Some(hit) = self.cache.get(&(weight_bold, ch)) {
            return hit.clone();
        }
        let selected = if weight_bold {
            self.bold.as_ref().or(self.regular.as_ref())
        } else {
            self.regular.as_ref().or(self.bold.as_ref())
        };
        let built = if let Some(font) = selected {
            Self::build_glyph_from_font(font, ch)
        } else {
            None
        }
        .unwrap_or_else(|| CachedGlyph {
            advance_em: fallback_char_advance_em(ch),
            cmds_em: Vec::new(),
            native_bold: false,
            has_outline: false,
        });

        self.cache.insert((weight_bold, ch), built.clone());
        built
    }

    fn build_glyph_from_font(font: &FontBinary, ch: char) -> Option<CachedGlyph> {
        let face = ttf_parser::Face::parse(&font.bytes, font.face_index).ok()?;
        let gid = face.glyph_index(ch)?;
        let inv_upem = 1.0 / font.units_per_em;
        let advance_em = face
            .glyph_hor_advance(gid)
            .map_or_else(|| fallback_char_advance_em(ch), |adv| f32::from(adv) * inv_upem);
        if ch.is_whitespace() {
            return Some(CachedGlyph {
                advance_em,
                cmds_em: Vec::new(),
                native_bold: font.native_bold,
                has_outline: true,
            });
        }
        let mut collector = EmOutlineCollector {
            inv_upem,
            cmds: Vec::new(),
        };
        if face.outline_glyph(gid, &mut collector).is_none() || collector.cmds.is_empty() {
            return None;
        }
        Some(CachedGlyph {
            advance_em,
            cmds_em: collector.cmds,
            native_bold: font.native_bold,
            has_outline: true,
        })
    }

    fn measure(&mut self, text: &str, size_px: f32, weight_bold: bool) -> f32 {
        let sz = size_px.max(1.0);
        text.chars()
            .map(|ch| self.glyph(ch, weight_bold).advance_em * sz)
            .sum()
    }
}

fn fallback_char_advance_em(ch: char) -> f32 {
    if ch == ' ' {
        0.34
    } else if ch.is_ascii() {
        0.62
    } else {
        1.0
    }
}

// --- `TinySkiaPainter` implementing `tank_client::painter::Painter` ---

pub struct TinySkiaPainter {
    pixmap: Pixmap,
    current_transform: Transform,
    current_mask: Option<Mask>,
    stack: Vec<(Transform, Option<Mask>)>,
    sprites: Rc<RefCell<HashMap<SpriteId, Arc<Pixmap>>>>,
    layers: HashMap<u8, (LayerKey, Pixmap)>,
    fonts: Rc<RefCell<FontSystem>>,
}

impl TinySkiaPainter {
    pub fn new(width: u32, height: u32) -> Self {
        let pixmap = Pixmap::new(width.max(1), height.max(1)).expect("valid backing pixmap size");
        let fonts = Rc::new(RefCell::new(FontSystem::detect_system_fonts()));
        Self {
            pixmap,
            current_transform: Transform::identity(),
            current_mask: None,
            stack: Vec::with_capacity(16),
            sprites: Rc::new(RefCell::new(HashMap::with_capacity(256))),
            layers: HashMap::with_capacity(4),
            fonts,
        }
    }

    fn new_offscreen(
        width: u32,
        height: u32,
        sprites: Rc<RefCell<HashMap<SpriteId, Arc<Pixmap>>>>,
        fonts: Rc<RefCell<FontSystem>>,
    ) -> Self {
        let pixmap =
            Pixmap::new(width.max(1), height.max(1)).expect("valid offscreen layer pixmap");
        Self {
            pixmap,
            current_transform: Transform::identity(),
            current_mask: None,
            stack: Vec::with_capacity(8),
            sprites,
            layers: HashMap::new(),
            fonts,
        }
    }

    pub fn font_label(&self) -> String {
        self.fonts.borrow().font_label.clone()
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
            }
        }
        self.pixmap
            .save_png(path)
            .map_err(|e| format!("failed to write PNG {}: {e}", path.display()))
    }

    fn fill_skia_path(&mut self, path: &SkiaPath, color: Rgba) {
        if color.a == 0 {
            return;
        }
        let paint = solid_paint(color);
        self.pixmap.fill_path(
            path,
            &paint,
            FillRule::Winding,
            self.current_transform,
            self.current_mask.as_ref(),
        );
    }

    fn stroke_skia_path(&mut self, path: &SkiaPath, color: Rgba, style: StrokeStyle) {
        if color.a == 0 || style.width <= 0.0 {
            return;
        }
        let paint = solid_paint(color);
        let stroke = to_skia_stroke(style);
        self.pixmap.stroke_path(
            path,
            &paint,
            &stroke,
            self.current_transform,
            self.current_mask.as_ref(),
        );
    }

    fn draw_fallback_glyph(&mut self, ch: char, pen_x: f32, baseline_y: f32, size_px: f32, color: Rgba) {
        if ch.is_whitespace() || color.a == 0 {
            return;
        }
        if ch.is_ascii() {
            if let Some(rows) = ascii_5x7_bitmap(ch) {
                let cell_w = (size_px * 0.56) / 5.0;
                let cell_h = (size_px * 0.74) / 7.0;
                let top_y = baseline_y - size_px * 0.74;
                for (ry, &row_bits) in rows.iter().enumerate() {
                    for rx in 0..5u8 {
                        if (row_bits & (1 << (4 - rx))) != 0 {
                            self.fill_rect(
                                pen_x + f32::from(rx) * cell_w,
                                top_y + (ry as f32) * cell_h,
                                cell_w.max(0.9),
                                cell_h.max(0.9),
                                color,
                            );
                        }
                    }
                }
                return;
            }
        }

        // Clean CJK fallback glyph emblem when running on a headless host without CJK fonts:
        // rounded frame + deterministic inner radical strokes hashed from `ch`.
        let box_s = size_px * 0.84;
        let gx = pen_x + size_px * 0.08;
        let gy = baseline_y - size_px * 0.78;
        let sw = (size_px * 0.08).max(0.8);
        let st = StrokeStyle::round(sw);
        self.stroke_rounded_rect(gx, gy, box_s, box_s, box_s * 0.14, color, st);
        let h = (ch as u32).wrapping_mul(0x9E37_79B9);
        let pad = box_s * 0.22;
        let mid_x = gx + box_s * 0.5;
        let mid_y = gy + box_s * 0.5;
        self.stroke_line(gx + pad, mid_y, gx + box_s - pad, mid_y, color, st);
        if (h & 1) != 0 {
            self.stroke_line(mid_x, gy + pad, mid_x, gy + box_s - pad, color, st);
        }
        if (h & 2) != 0 {
            self.stroke_line(
                gx + pad,
                gy + pad,
                gx + box_s - pad,
                gy + box_s - pad,
                color,
                st,
            );
        } else {
            self.stroke_line(
                gx + box_s - pad,
                gy + pad,
                gx + pad,
                gy + box_s - pad,
                color,
                st,
            );
        }
    }
}

impl Painter for TinySkiaPainter {
    fn size_px(&self) -> (u32, u32) {
        (self.pixmap.width(), self.pixmap.height())
    }

    fn clear(&mut self, color: Rgba) {
        self.pixmap.fill(to_skia_color(color));
    }

    fn save(&mut self) {
        self.stack
            .push((self.current_transform, self.current_mask.clone()));
    }

    fn restore(&mut self) {
        if let Some((xf, mask)) = self.stack.pop() {
            self.current_transform = xf;
            self.current_mask = mask;
        }
    }

    fn set_transform(&mut self, xf: Affine2d) {
        self.current_transform = to_skia_transform(xf);
    }

    fn clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let pw = self.pixmap.width();
        let ph = self.pixmap.height();
        if w <= 0.0 || h <= 0.0 {
            self.current_mask = Mask::new(pw, ph);
            return;
        }
        let Some(rect) = Rect::from_xywh(x, y, w, h) else {
            return;
        };
        let path = PathBuilder::from_rect(rect);
        if let Some(ref mut mask) = self.current_mask {
            mask.intersect_path(&path, FillRule::Winding, true, self.current_transform);
        } else if let Some(mut mask) = Mask::new(pw, ph) {
            mask.fill_path(&path, FillRule::Winding, true, self.current_transform);
            self.current_mask = Some(mask);
        }
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        if w <= 0.0 || h <= 0.0 || color.a == 0 {
            return;
        }
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            let paint = solid_paint(color);
            self.pixmap.fill_rect(
                rect,
                &paint,
                self.current_transform,
                self.current_mask.as_ref(),
            );
        }
    }

    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba, stroke: StrokeStyle) {
        if w <= 0.0 || h <= 0.0 || color.a == 0 || stroke.width <= 0.0 {
            return;
        }
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            let path = PathBuilder::from_rect(rect);
            self.stroke_skia_path(&path, color, stroke);
        }
    }

    fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
        if let Some(path) = build_rounded_rect_path(x, y, w, h, radius) {
            self.fill_skia_path(&path, color);
        }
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
        if let Some(path) = build_rounded_rect_path(x, y, w, h, radius) {
            self.stroke_skia_path(&path, color, stroke);
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: Rgba) {
        if r <= 0.0 || color.a == 0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            self.fill_skia_path(&path, color);
        }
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
        let Some(path) = PathBuilder::from_circle(cx, cy, r) else {
            return;
        };
        let skia_stops: Vec<tiny_skia::GradientStop> = stops
            .iter()
            .map(|s| tiny_skia::GradientStop::new(s.offset.clamp(0.0, 1.0), to_skia_color(s.color)))
            .collect();
        let shader = LinearGradient::new(
            Point::from_xy(x0, y0),
            Point::from_xy(x1, y1),
            skia_stops,
            SpreadMode::Pad,
            Transform::identity(),
        );
        if let Some(shader) = shader {
            let paint = Paint {
                shader,
                blend_mode: BlendMode::SourceOver,
                anti_alias: true,
                force_hq_pipeline: false,
            };
            self.pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                self.current_transform,
                self.current_mask.as_ref(),
            );
        } else {
            self.fill_skia_path(&path, stops[0].color);
        }
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, color: Rgba, stroke: StrokeStyle) {
        if r <= 0.0 || color.a == 0 || stroke.width <= 0.0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            self.stroke_skia_path(&path, color, stroke);
        }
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
        if (x1 - x0).hypot(y1 - y0) < 1e-4 {
            if stroke.cap == LineCapStyle::Round {
                self.fill_circle(x0, y0, stroke.width * 0.5, color);
            } else if stroke.cap == LineCapStyle::Square {
                let half = stroke.width * 0.5;
                self.fill_rect(x0 - half, y0 - half, stroke.width, stroke.width, color);
            }
            return;
        }
        let mut pb = PathBuilder::with_capacity(2, 2);
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(path) = pb.finish() {
            self.stroke_skia_path(&path, color, stroke);
        }
    }

    fn stroke_polyline(
        &mut self,
        points: &[(f32, f32)],
        closed: bool,
        color: Rgba,
        stroke: StrokeStyle,
    ) {
        if points.len() < 2 || color.a == 0 || stroke.width <= 0.0 {
            return;
        }
        let mut pb = PathBuilder::with_capacity(points.len() + 1, points.len());
        pb.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            pb.line_to(x, y);
        }
        if closed {
            pb.close();
        }
        if let Some(path) = pb.finish() {
            self.stroke_skia_path(&path, color, stroke);
        }
    }

    fn fill_polygon(&mut self, points: &[(f32, f32)], color: Rgba) {
        if points.len() < 3 || color.a == 0 {
            return;
        }
        let mut pb = PathBuilder::with_capacity(points.len() + 1, points.len());
        pb.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            pb.line_to(x, y);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            self.fill_skia_path(&path, color);
        }
    }

    fn fill_path(&mut self, cmds: &[PathCmd], color: Rgba) {
        if color.a == 0 || cmds.is_empty() {
            return;
        }
        if let Some(path) = build_skia_path(cmds) {
            self.fill_skia_path(&path, color);
        }
    }

    fn stroke_path(&mut self, cmds: &[PathCmd], color: Rgba, stroke: StrokeStyle) {
        if color.a == 0 || stroke.width <= 0.0 || cmds.is_empty() {
            return;
        }
        if let Some(path) = build_skia_path(cmds) {
            self.stroke_skia_path(&path, color, stroke);
        }
    }

    fn register_sprite(&mut self, id: SpriteId, bitmap: &BitmapRgba) {
        let Some(mut pm) = Pixmap::new(bitmap.width, bitmap.height) else {
            return;
        };
        for (dst, rgba) in pm.pixels_mut().iter_mut().zip(bitmap.data.chunks_exact(4)) {
            *dst = ColorU8::from_rgba(rgba[0], rgba[1], rgba[2], rgba[3]).premultiply();
        }
        self.sprites.borrow_mut().insert(id, Arc::new(pm));
    }

    fn has_sprite(&self, id: SpriteId) -> bool {
        self.sprites.borrow().contains_key(&id)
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
        if dst_w <= 0.0 || dst_h <= 0.0 || alpha <= 0.0 {
            return;
        }
        let sprite = self.sprites.borrow().get(&id).cloned();
        let Some(sprite) = sprite else {
            return;
        };
        let sx = dst_w / (sprite.width() as f32);
        let sy = dst_h / (sprite.height() as f32);
        let local_xf = Transform::from_row(sx, 0.0, 0.0, sy, dst_x, dst_y);
        let xf = local_xf.post_concat(self.current_transform);
        // Use Bicubic for crisp rotated skin sprites (< 0x8000_0000) and Bilinear for pre-baked radial VFX.
        let quality = if id.0 < 0x8000_0000 {
            FilterQuality::Bicubic
        } else {
            FilterQuality::Bilinear
        };
        let paint = PixmapPaint {
            opacity: alpha.clamp(0.0, 1.0),
            blend_mode: BlendMode::SourceOver,
            quality,
        };
        self.pixmap.draw_pixmap(
            0,
            0,
            sprite.as_ref().as_ref(),
            &paint,
            xf,
            self.current_mask.as_ref(),
        );
    }

    fn draw_cached_layer(
        &mut self,
        key: LayerKey,
        dst_x: f32,
        dst_y: f32,
        build: &mut dyn FnMut(&mut dyn Painter),
    ) {
        let needs_rebuild = self
            .layers
            .get(&key.slot)
            .is_none_or(|(cached_key, _)| *cached_key != key);
        if needs_rebuild {
            let mut offscreen = Self::new_offscreen(
                key.width,
                key.height,
                Rc::clone(&self.sprites),
                Rc::clone(&self.fonts),
            );
            build(&mut offscreen);
            self.layers.insert(key.slot, (key, offscreen.pixmap));
        }
        if let Some((_, layer_pm)) = self.layers.get(&key.slot) {
            let paint = PixmapPaint {
                opacity: 1.0,
                blend_mode: BlendMode::SourceOver,
                quality: FilterQuality::Bilinear,
            };
            self.pixmap.draw_pixmap(
                0,
                0,
                layer_pm.as_ref(),
                &paint,
                Transform::from_translate(dst_x, dst_y),
                self.current_mask.as_ref(),
            );
        }
    }

    fn measure_text(&mut self, text: &str, size_px: f32, weight_bold: bool) -> f32 {
        self.fonts.borrow_mut().measure(text, size_px, weight_bold)
    }

    fn draw_text(&mut self, text: &str, x: f32, y: f32, style: TextStyle) {
        if text.is_empty() || style.color.a == 0 || style.size_px <= 0.0 {
            return;
        }
        let sz = style.size_px;
        let (total_w, (asc_em, desc_em), glyphs): (f32, (f32, f32), Vec<(char, CachedGlyph)>) = {
            let mut fs = self.fonts.borrow_mut();
            let w = fs.measure(text, sz, style.weight_bold);
            let metrics = fs.metrics_em(style.weight_bold);
            let gs = text
                .chars()
                .map(|ch| (ch, fs.glyph(ch, style.weight_bold)))
                .collect();
            (w, metrics, gs)
        };

        let mut pen_x = match style.align {
            TextAlign::Left => x,
            TextAlign::Center => x - 0.5 * total_w,
            TextAlign::Right => x - total_w,
        };
        let baseline_y = match style.baseline {
            TextBaseline::Alphabetic => y,
            TextBaseline::Top => y + asc_em * sz,
            TextBaseline::Middle => y + 0.5 * (asc_em + desc_em) * sz,
        };

        for (ch, glyph) in glyphs {
            if glyph.has_outline {
                if !glyph.cmds_em.is_empty() {
                    if let Some(path) = build_glyph_path(&glyph.cmds_em, pen_x, baseline_y, sz) {
                        self.fill_skia_path(&path, style.color);
                        if style.weight_bold && !glyph.native_bold {
                            self.stroke_skia_path(
                                &path,
                                style.color,
                                StrokeStyle::round((sz * 0.032).max(0.28)),
                            );
                        }
                    }
                }
            } else {
                self.draw_fallback_glyph(ch, pen_x, baseline_y, sz, style.color);
            }
            pen_x += glyph.advance_em * sz;
        }
    }
}

// --- Pure Geometry & Color Helpers ---

#[inline]
fn to_skia_color(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

#[inline]
fn solid_paint(c: Rgba) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(c.r, c.g, c.b, c.a);
    paint.anti_alias = true;
    paint
}

#[inline]
fn to_skia_transform(xf: Affine2d) -> Transform {
    Transform::from_row(xf.a, xf.b, xf.c, xf.d, xf.e, xf.f)
}

#[inline]
fn to_skia_stroke(style: StrokeStyle) -> Stroke {
    Stroke {
        width: style.width.max(0.01),
        miter_limit: 4.0,
        line_cap: match style.cap {
            LineCapStyle::Butt => LineCap::Butt,
            LineCapStyle::Round => LineCap::Round,
            LineCapStyle::Square => LineCap::Square,
        },
        line_join: match style.join {
            LineJoinStyle::Miter => LineJoin::Miter,
            LineJoinStyle::Round => LineJoin::Round,
            LineJoinStyle::Bevel => LineJoin::Bevel,
        },
        dash: None,
    }
}

fn build_rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<SkiaPath> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.clamp(0.0, 0.5 * w.min(h));
    if r <= 1e-4 {
        return Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
    }
    const KAPPA: f32 = 0.552_284_8;
    let k = r * KAPPA;
    let x1 = x + w;
    let y1 = y + h;
    let mut pb = PathBuilder::with_capacity(10, 22);
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn build_skia_path(cmds: &[PathCmd]) -> Option<SkiaPath> {
    let mut pb = PathBuilder::with_capacity(cmds.len(), cmds.len() * 2);
    for &cmd in cmds {
        match cmd {
            PathCmd::MoveTo(x, y) => pb.move_to(x, y),
            PathCmd::LineTo(x, y) => pb.line_to(x, y),
            PathCmd::QuadTo(cx, cy, x, y) => pb.quad_to(cx, cy, x, y),
            PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => pb.cubic_to(c1x, c1y, c2x, c2y, x, y),
            PathCmd::Close => pb.close(),
        }
    }
    pb.finish()
}

fn build_glyph_path(
    cmds_em: &[PathCmd],
    pen_x: f32,
    baseline_y: f32,
    scale: f32,
) -> Option<SkiaPath> {
    let mut pb = PathBuilder::with_capacity(cmds_em.len(), cmds_em.len() * 2);
    for &cmd in cmds_em {
        match cmd {
            PathCmd::MoveTo(x, y) => pb.move_to(pen_x + x * scale, baseline_y + y * scale),
            PathCmd::LineTo(x, y) => pb.line_to(pen_x + x * scale, baseline_y + y * scale),
            PathCmd::QuadTo(cx, cy, x, y) => pb.quad_to(
                pen_x + cx * scale,
                baseline_y + cy * scale,
                pen_x + x * scale,
                baseline_y + y * scale,
            ),
            PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => pb.cubic_to(
                pen_x + c1x * scale,
                baseline_y + c1y * scale,
                pen_x + c2x * scale,
                baseline_y + c2y * scale,
                pen_x + x * scale,
                baseline_y + y * scale,
            ),
            PathCmd::Close => pb.close(),
        }
    }
    pb.finish()
}

/// Compact 5x7 ASCII fallback bitmap table for digits, uppercase letters, and punctuation.
fn ascii_5x7_bitmap(ch: char) -> Option<[u8; 7]> {
    let upper = ch.to_ascii_uppercase();
    Some(match upper {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        _ => return None,
    })
}

fn main() -> Result<(), String> {
    let args = parse_cli_args()?;

    let pack = if args.no_skin {
        None
    } else if let Some(dir) = auto_locate_skin_dir(args.skin_dir) {
        match RawAssetPack::load_from_dir(&dir) {
            Ok(loaded) if !loaded.is_empty() => {
                println!(
                    "[render_png] loaded {} skin asset files from {}",
                    loaded.files.len(),
                    dir.display()
                );
                Some(loaded)
            }
            Ok(_) => {
                eprintln!(
                    "[render_png] skin directory {} was empty; falling back to pure vector mode",
                    dir.display()
                );
                None
            }
            Err(err) => {
                eprintln!(
                    "[render_png] failed to read skin directory {} ({}); falling back to pure vector mode",
                    dir.display(),
                    err
                );
                None
            }
        }
    } else {
        eprintln!(
            "[render_png] local_assets/skins/4399_original not found; rendering pure vector fallback"
        );
        None
    };

    let mut harness = BusyBenchHarness::new(pack.as_ref());
    for _ in 0..args.ticks {
        harness.step_25hz();
    }

    let viewport = Viewport::from_backing_pixels(args.width, args.height);
    let mut painter = TinySkiaPainter::new(args.width, args.height);

    // Render one warm frame to populate cached layers (maze slot 0 & HUD slot 1), then render final frame.
    let _ = harness.render_frame(&mut painter, viewport, args.alpha);
    let counts = harness.render_frame(&mut painter, viewport, args.alpha);

    painter.save_png(&args.out_path)?;
    println!(
        "[render_png] saved {}x{} PNG (tick={}, font={}) -> {}",
        args.width,
        args.height,
        harness.tick(),
        painter.font_label(),
        args.out_path.display()
    );
    println!(
        "[render_png] counts: tanks={}, projectiles={}, clouds={}, sparks={}, mines={}, lasers={}, death_rays={}",
        counts.tanks,
        counts.projectiles,
        counts.clouds,
        counts.sparks,
        counts.mines,
        counts.lasers,
        counts.death_rays
    );
    Ok(())
}
