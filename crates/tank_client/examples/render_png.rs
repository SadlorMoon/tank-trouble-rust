//! Offline CLI headless PNG self-inspection tool (`TinySkiaPainter: Painter`).
//!
//! Renders eight deterministic Pure-4399 inspection scenes to high-DPI PNG images using
//! `tiny-skia` and `ttf-parser`:
//! - `busy` (default): T6.0 8-tank 4-team full VFX + HUD + overhead Chinese nameplates benchmark.
//! - `menu`: Light-4399 4-Tab floating modal (`Tab 1: 原版 1v1`) + right 9-button quick rail + 1v1 stage.
//! - `multi_8p`: `Tab 2: 多人/联机` 2-8P Free Team Builder with 8 multi-faction seats & AI personalities.
//! - `settings`: `Tab 3: 对战设置` 2-column battle, audio, nameplate (`LabelMode`), and touch settings grid.
//! - `replay_bar`: `.ttrep` v2 Replay mode with kill markers and the speed pill.
//! - `touch_mobile`: Mobile touch virtual analog joystick, fire button, safe-area rail, and layout editor.
//! - `duel`: `1P vs Laika` mid-combat with Classic 4399 mouse crosshair & 60px-tethered scope circle.
//! - `victory`: `1P vs Laika` `RoundPhase::Frozen` centered victory banner + bottom HUD score smoke.
//!
//! Usage:
//!   cargo run -p tank_client --example render_png -- [options]
//!
//! Options:
//!   --scene <kind>     Scene: busy | menu | multi_8p | settings | replay_bar | touch_mobile | duel | victory
//!   --out <path>       Output PNG path (default: target/<scene>_scene_4399.png)
//!   --width <u32>      Backing image width in pixels (default: 1384)
//!   --height <u32>     Backing image height in pixels (default: 960)
//!   --ticks <u32>      Additional 25 Hz ticks to advance (default: 60)
//!   --alpha <f32>      Sub-tick interpolation alpha in 0.0..=1.0 (default: 0.5)
//!   --dpr <f32>        Device pixel ratio; the CSS size is width/dpr × height/dpr (default: 1)
//!   --skin-dir <path>  Override skin directory (default: auto-detect local_assets/skins/4399_original)
//!   --no-skin          Disable PNG skin pack to inspect pure vector fallback rendering

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use tank_client::interpolate::Interpolator;
use tank_client::painter::{
    Affine2d, BitmapRgba, GradientStop, LayerKey, LineCapStyle, LineJoinStyle, Painter, PathCmd,
    Rgba, SpriteId, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
};
use tank_client::render::{arena_origin, arena_stage_view, RenderOptions, SceneRenderer};
use tank_client::{
    BusyBenchHarness, BusyFrameCounts, ClientApp, DuelPreset, MatchSetup, MenuTab, MouseMode,
    RawAssetPack, SlotRole,
};
use tank_core::{
    Battle, BattleSettings, Cell, CrateSettings, EquipmentKind, Maze, MazeOptions, Point as CorePoint,
    RenderSnapshot, RoundPhase, TankInput, TankPose, TtrepReplay, WeaponKind,
};
use tiny_skia::{
    BlendMode, Color, ColorU8, FillRule, FilterQuality, LineCap, LineJoin, LinearGradient, Mask,
    Paint, Path as SkiaPath, PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, Rect,
    SpreadMode, Stroke, Transform,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SceneKind {
    #[default]
    Busy,
    Menu,
    Multi8p,
    Settings,
    ReplayBar,
    TouchMobile,
    Duel,
    Victory,
    /// A `.ttrep` given with `--replay`, played to `--ticks` and shown with the battle layout.
    ReplayFile,
}

impl SceneKind {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "busy" => Ok(Self::Busy),
            "menu" => Ok(Self::Menu),
            "multi_8p" => Ok(Self::Multi8p),
            "settings" => Ok(Self::Settings),
            "replay_bar" => Ok(Self::ReplayBar),
            "touch_mobile" => Ok(Self::TouchMobile),
            "duel" => Ok(Self::Duel),
            "victory" => Ok(Self::Victory),
            "replay_file" => Ok(Self::ReplayFile),
            other => Err(format!(
                "invalid --scene '{other}' (expected: busy | menu | multi_8p | settings | replay_bar | touch_mobile | duel | victory)"
            )),
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::Menu => "menu",
            Self::Multi8p => "multi_8p",
            Self::Settings => "settings",
            Self::ReplayBar => "replay_bar",
            Self::TouchMobile => "touch_mobile",
            Self::Duel => "duel",
            Self::Victory => "victory",
            Self::ReplayFile => "replay_file",
        }
    }

    const fn default_out_path(self) -> &'static str {
        match self {
            Self::Busy => "target/busy_scene_4399.png",
            Self::Menu => "target/menu_scene_4399.png",
            Self::Multi8p => "target/multi_8p_scene_4399.png",
            Self::Settings => "target/settings_scene_4399.png",
            Self::ReplayBar => "target/replay_bar_scene_4399.png",
            Self::TouchMobile => "target/touch_mobile_scene_4399.png",
            Self::Duel => "target/duel_scene_4399.png",
            Self::Victory => "target/victory_scene_4399.png",
            Self::ReplayFile => "target/replay_file_scene_4399.png",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VfxStripKind {
    DeathRay,
    Shield,
    Toro,
    RcLaser,
    Explosions,
}

impl VfxStripKind {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "death_ray" | "deathray" => Ok(Self::DeathRay),
            "shield" => Ok(Self::Shield),
            "toro" | "el_toro" => Ok(Self::Toro),
            "rc_laser" | "rclaser" => Ok(Self::RcLaser),
            "explosions" | "explosion" => Ok(Self::Explosions),
            other => Err(format!(
                "invalid --vfx-strip '{other}' (expected: death_ray | shield | toro | rc_laser | explosions)"
            )),
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::DeathRay => "death_ray",
            Self::Shield => "shield",
            Self::Toro => "toro",
            Self::RcLaser => "rc_laser",
            Self::Explosions => "explosions",
        }
    }

    const fn default_out_path(self) -> &'static str {
        match self {
            Self::DeathRay => "target/vfx_strip_death_ray.png",
            Self::Shield => "target/vfx_strip_shield.png",
            Self::Toro => "target/vfx_strip_toro.png",
            Self::RcLaser => "target/vfx_strip_rc_laser.png",
            Self::Explosions => "target/vfx_strip_explosions.png",
        }
    }
}

struct CliArgs {
    scene: SceneKind,
    vfx_strip: Option<VfxStripKind>,
    out_path: PathBuf,
    width: u32,
    height: u32,
    ticks: u32,
    alpha: f32,
    skin_dir: Option<PathBuf>,
    no_skin: bool,
    replay: Option<PathBuf>,
    dpr: f32,
}

fn print_usage() {
    eprintln!(
        "Usage: render_png [--scene <busy|menu|multi_8p|settings|replay_bar|touch_mobile|duel|victory>] [--vfx-strip <death_ray|shield|toro|rc_laser|explosions>] [--out <path>] [--width <u32>] [--height <u32>] [--ticks <u32>] [--alpha <f32>] [--skin-dir <path>] [--no-skin] [--dpr <f32>] [--scene replay_file --replay <file.ttrep>]"
    );
}

fn parse_cli_args() -> Result<CliArgs, String> {
    let mut scene = SceneKind::Busy;
    let mut vfx_strip: Option<VfxStripKind> = None;
    let mut explicit_out: Option<PathBuf> = None;
    let mut explicit_size = false;
    let mut width = 1384u32;
    let mut height = 960u32;
    let mut ticks = 60u32;
    let mut alpha = 0.5_f32;
    let mut skin_dir = None;
    let mut no_skin = false;
    let mut replay = None;
    let mut dpr = 1.0_f32;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if let Some(val) = arg.strip_prefix("--scene=") {
            scene = SceneKind::parse(val)?;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--vfx-strip=") {
            vfx_strip = Some(VfxStripKind::parse(val)?);
            continue;
        }
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                std::process::exit(0);
            }
            "--scene" => {
                let val = args.next().ok_or(
                    "--scene requires one of: busy | menu | multi_8p | settings | replay_bar | touch_mobile | duel | victory",
                )?;
                scene = SceneKind::parse(&val)?;
            }
            "--vfx-strip" => {
                let val = args.next().ok_or(
                    "--vfx-strip requires one of: death_ray | shield | toro | rc_laser | explosions",
                )?;
                vfx_strip = Some(VfxStripKind::parse(&val)?);
            }
            "--out" => {
                let val = args.next().ok_or("--out requires a path value")?;
                explicit_out = Some(PathBuf::from(val));
            }
            "--width" => {
                let val = args.next().ok_or("--width requires a u32 value")?;
                width = val
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --width: {val}"))?
                    .max(64);
                explicit_size = true;
            }
            "--height" => {
                let val = args.next().ok_or("--height requires a u32 value")?;
                height = val
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --height: {val}"))?
                    .max(64);
                explicit_size = true;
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
            "--replay" => {
                let val = args.next().ok_or("--replay requires a .ttrep path")?;
                replay = Some(PathBuf::from(val));
            }
            "--dpr" => {
                let val = args.next().ok_or("--dpr requires an f32 value")?;
                dpr = val
                    .parse::<f32>()
                    .map_err(|_| format!("invalid --dpr: {val}"))?
                    .clamp(0.5, 4.0);
            }
            "--no-skin" => {
                no_skin = true;
            }
            other => {
                return Err(format!("unknown CLI flag: {other}"));
            }
        }
    }

    if vfx_strip.is_some() && !explicit_size {
        width = 2400;
        height = 1080;
    }

    let out_path = explicit_out.unwrap_or_else(|| {
        if let Some(strip) = vfx_strip {
            PathBuf::from(strip.default_out_path())
        } else {
            PathBuf::from(scene.default_out_path())
        }
    });

    Ok(CliArgs {
        scene,
        vfx_strip,
        out_path,
        width,
        height,
        ticks,
        alpha,
        skin_dir,
        no_skin,
        replay,
        dpr,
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
        let skia_stops = build_skia_stops(stops);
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
        if stops.iter().all(|s| s.color.a == 0) {
            return;
        }
        let Some(path) = PathBuilder::from_circle(cx, cy, r) else {
            return;
        };
        if stops.len() == 1 || !grad_r.is_finite() || grad_r <= 1e-4 {
            if let Some(last) = stops.last() {
                self.fill_skia_path(&path, last.color);
            }
            return;
        }
        let skia_stops = build_skia_stops(stops);
        let center = Point::from_xy(grad_cx, grad_cy);
        let shader = RadialGradient::new(
            center,
            center,
            grad_r,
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
        } else if let Some(last) = stops.last() {
            self.fill_skia_path(&path, last.color);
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
        if points.len() < 2 || stroke.width <= 0.0 || stops.is_empty() {
            return;
        }
        if stops.iter().all(|s| s.color.a == 0) {
            return;
        }
        if stops.len() == 1 || ((x1 - x0).abs() <= 1e-4 && (y1 - y0).abs() <= 1e-4) {
            self.stroke_polyline(points, closed, stops[0].color, stroke);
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
        let Some(path) = pb.finish() else {
            return;
        };
        let skia_stops = build_skia_stops(stops);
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
            let skia_stroke = to_skia_stroke(stroke);
            self.pixmap.stroke_path(
                &path,
                &paint,
                &skia_stroke,
                self.current_transform,
                self.current_mask.as_ref(),
            );
        } else {
            self.stroke_skia_path(&path, stops[0].color, stroke);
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
        if stops.iter().all(|s| s.color.a == 0) {
            return;
        }
        let Some(path) = build_skia_path(cmds) else {
            return;
        };
        if stops.len() == 1 || !grad_r.is_finite() || grad_r <= 1e-4 {
            if let Some(last) = stops.last() {
                self.fill_skia_path(&path, last.color);
            }
            return;
        }
        let skia_stops = build_skia_stops(stops);
        let center = Point::from_xy(grad_cx, grad_cy);
        let shader = RadialGradient::new(
            center,
            center,
            grad_r,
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
        } else if let Some(last) = stops.last() {
            self.fill_skia_path(&path, last.color);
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

fn build_skia_stops(stops: &[GradientStop]) -> Vec<tiny_skia::GradientStop> {
    let mut out = Vec::with_capacity(stops.len());
    let mut prev = 0.0_f32;
    for stop in stops {
        let raw = if stop.offset.is_finite() {
            stop.offset.clamp(0.0, 1.0)
        } else {
            prev
        };
        let pos = raw.max(prev);
        prev = pos;
        out.push(tiny_skia::GradientStop::new(pos, to_skia_color(stop.color)));
    }
    out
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
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '~' => [0b00000, 0b00000, 0b01101, 0b10010, 0b00000, 0b00000, 0b00000],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        _ => return None,
    })
}

fn world_to_css(viewport: Viewport, snapshot: &RenderSnapshot, wx: f64, wy: f64) -> (f32, f32) {
    let origin = arena_origin(snapshot);
    let arena_xf = arena_stage_view(snapshot, origin, viewport);
    let (stage_x, stage_y) = arena_xf.apply((wx + origin.x) as f32, (wy + origin.y) as f32);
    let (bx, by) = viewport.stage_to_backing().apply(stage_x, stage_y);
    let inv_dpr = 1.0 / viewport.dpr.max(1e-4);
    (bx * inv_dpr, by * inv_dpr)
}

fn compute_duel_aim_css(viewport: Viewport, snapshot: &RenderSnapshot, tick: u32) -> (f32, f32) {
    let (gw, gh) = snapshot.dimensions();
    let scale = snapshot.scale().max(1.0);
    let maze_w = f64::from(gw) * scale;
    let maze_h = f64::from(gh) * scale;
    let center_x = 0.5 * maze_w;
    let center_y = 0.5 * maze_h;

    let tanks = snapshot.tanks();
    let Some(p0) = tanks.first() else {
        return world_to_css(viewport, snapshot, center_x, center_y);
    };
    let p0_pos = p0.pose.position;
    let target_pos = tanks
        .get(1)
        .filter(|t| t.alive)
        .map_or_else(|| (center_x, center_y), |t| (t.pose.position.x, t.pose.position.y));

    let raw_dx = target_pos.0 - p0_pos.x;
    let raw_dy = target_pos.1 - p0_pos.y;
    let raw_len = raw_dx.hypot(raw_dy);
    let (ux, uy) = if raw_len > 1e-3 {
        (raw_dx / raw_len, raw_dy / raw_len)
    } else {
        (1.0, 0.0)
    };

    // Weave angle keeps P1 maneuvering smoothly while holding cursor >60px out to showcase
    // both the classic 4399 crosshair and the 60px-tethered scope circle inside the maze.
    let weave = 0.38 * (f64::from(tick) * 0.14).sin();
    let (sw, cw) = weave.sin_cos();
    let dir_x = ux * cw - uy * sw;
    let dir_y = ux * sw + uy * cw;

    let margin = 22.0_f64;
    let max_x = (maze_w - margin).max(margin);
    let max_y = (maze_h - margin).max(margin);
    let mut aim_x = (p0_pos.x + dir_x * 138.0).clamp(margin, max_x);
    let mut aim_y = (p0_pos.y + dir_y * 138.0).clamp(margin, max_y);

    // If clamping near a border pulled the cursor inside the 60px tether, aim toward maze center.
    if (aim_x - p0_pos.x).hypot(aim_y - p0_pos.y) < 92.0 {
        let cdx = center_x - p0_pos.x;
        let cdy = center_y - p0_pos.y;
        let clen = cdx.hypot(cdy).max(1e-3);
        aim_x = (p0_pos.x + (cdx / clen) * 132.0).clamp(margin, max_x);
        aim_y = (p0_pos.y + (cdy / clen) * 132.0).clamp(margin, max_y);
    }

    world_to_css(viewport, snapshot, aim_x, aim_y)
}

fn render_busy_scene(
    pack: Option<&RawAssetPack>,
    painter: &mut TinySkiaPainter,
    viewport: Viewport,
    ticks: u32,
    alpha: f32,
) -> (u64, BusyFrameCounts) {
    let mut harness = BusyBenchHarness::new(pack);
    for _ in 0..ticks {
        harness.step_25hz();
    }
    // Render one warm frame to populate cached layers (maze slot 0 & HUD slot 1), then render final frame.
    let _ = harness.render_frame(painter, viewport, alpha);
    let counts = harness.render_frame(painter, viewport, alpha);
    (harness.tick(), counts)
}

fn render_menu_scene(
    pack: Option<&RawAssetPack>,
    painter: &mut TinySkiaPainter,
    viewport: Viewport,
) -> (u64, BusyFrameCounts) {
    let mut app = ClientApp::new(0x4399, pack);
    let _ = app.render_frame(painter, viewport, None);
    let counts = app.render_frame(painter, viewport, None);
    (app.active_snapshot().tick(), counts)
}

fn render_multi_8p_scene(
    pack: Option<&RawAssetPack>,
    painter: &mut TinySkiaPainter,
    viewport: Viewport,
    ticks: u32,
) -> (u64, BusyFrameCounts) {
    let mut app = ClientApp::new(0x4399, pack);
    let setup_8p = MatchSetup {
        preset: DuelPreset::VsLaika,
        slots: vec![
            SlotRole::Human(0),
            SlotRole::Laika,
            SlotRole::Human(1),
            SlotRole::Laika,
            SlotRole::Laika,
            SlotRole::Laika,
            SlotRole::Laika,
            SlotRole::Laika,
        ],
        player_names: (1..=8).map(|i| format!("选手 {i}")).collect(),
        teams: vec![
            Some(0),
            Some(0),
            Some(1),
            Some(1),
            Some(2),
            Some(2),
            Some(3),
            None,
        ],
        mode: tank_core::MatchMode::Brawl,
        brawl: false,
        large_maze: true,
        max_bullets: 6,
        crate_max: 5,
        crate_interval_mult: 0.5,
        use_smooth_collision: true,
        seed: 0x4399_8888,
    };
    app.session_mut().start_match(setup_8p);
    app.set_menu_open(false);
    app.session_mut().step_ticks_exact(ticks.min(45), viewport);
    app.configure_multi_8p_preview();

    let _ = app.render_frame(painter, viewport, None);
    let counts = app.render_frame(painter, viewport, None);
    (app.active_snapshot().tick(), counts)
}

fn render_settings_scene(
    pack: Option<&RawAssetPack>,
    painter: &mut TinySkiaPainter,
    viewport: Viewport,
) -> (u64, BusyFrameCounts) {
    let mut app = ClientApp::new(0x4399, pack);
    app.session_mut().mouse_mut().set_mode(MouseMode::Classic);
    app.set_active_tab(MenuTab::Settings);
    app.set_menu_open(true);
    let _ = app.render_frame(painter, viewport, None);
    let counts = app.render_frame(painter, viewport, None);
    (app.active_snapshot().tick(), counts)
}

fn render_replay_bar_scene(
    pack: Option<&RawAssetPack>,
    painter: &mut TinySkiaPainter,
    viewport: Viewport,
    ticks: u32,
) -> (u64, BusyFrameCounts) {
    let mut app = ClientApp::new(0x4399, pack);
    app.start_selected_duel();
    app.session_mut().mouse_mut().set_mode(MouseMode::Classic);

    for step in 0..800u32 {
        if app.session().battle().round_number() >= 2 {
            break;
        }
        let phase = app.session().snapshot().phase();
        if matches!(phase, RoundPhase::Playing) {
            if let Some(laika) = app.session().snapshot().tanks().get(1).filter(|t| t.alive) {
                let (cx, cy) = world_to_css(
                    viewport,
                    app.session().snapshot(),
                    laika.pose.position.x,
                    laika.pose.position.y,
                );
                app.on_pointer_move(cx, cy, true, viewport);
            }
            if step < 400 && step % 32 == 0 {
                for code in ["Digit0", "Digit5", "Space"] {
                    let _ = app.on_key_event(code, true);
                    let _ = app.on_key_event(code, false);
                }
            }
        }
        app.session_mut().step_ticks_exact(1, viewport);
    }

    let raw_bytes = app
        .session()
        .completed_replays()
        .first()
        .cloned()
        .unwrap_or_else(|| {
            TtrepReplay {
                seed: 0x4399,
                tank_count: 2,
                fixed_maze: Some(MazeOptions {
                    width: 8,
                    height: 5,
                    open_dead_ends: false,
                }),
                max_bullets: 5,
                use_smooth_collision: true,
                crate_max: 3,
                crate_interval_mult: 1.0,
                names: vec!["玩家 1".to_owned(), "Laika AI".to_owned()],
                total_ticks: 120,
                inputs: vec![0b1_0001; 240],
                initial_state: None,
                tick_actions: Vec::new(),
                portraits: Vec::new(),
                round: None,
            }
            .encode()
            .expect("encode fallback replay")
            .into()
        });

    let _ = app.load_replay_bytes("单机挑战 Laika 回放", &raw_bytes);
    let target_steps = ticks.clamp(12, 90);
    for _ in 0..target_steps {
        let _ = app.render_frame(painter, viewport, Some(40.0));
    }
    let counts = app.render_frame(painter, viewport, None);
    (app.active_snapshot().tick(), counts)
}

/// Plays a recorded match up to `ticks` (25 per second) and paints that moment.
fn render_replay_file_scene(
    pack: Option<&RawAssetPack>,
    painter: &mut TinySkiaPainter,
    viewport: Viewport,
    bytes: &[u8],
    ticks: u32,
) -> Result<(u64, BusyFrameCounts), String> {
    let mut app = ClientApp::new(0x4399, pack);
    app.load_replay_bytes("回放", bytes)?;
    // 40 ms per frame is one tick at 1x; paint every frame so effects build up as in play.
    for _ in 0..ticks {
        let _ = app.render_frame(painter, viewport, Some(40.0));
    }
    let counts = app.render_frame(painter, viewport, None);
    Ok((app.active_snapshot().tick(), counts))
}

fn render_touch_mobile_scene(
    pack: Option<&RawAssetPack>,
    painter: &mut TinySkiaPainter,
    viewport: Viewport,
    ticks: u32,
) -> (u64, BusyFrameCounts) {
    let mut app = ClientApp::new(0x4399, pack);
    app.start_selected_duel();
    app.set_coarse_pointer_device(true);
    app.set_safe_area_insets(0.0, 20.0, 10.0, 20.0);
    app.session_mut().step_ticks_exact(ticks.min(50), viewport);
    app.open_touch_editor_preview();

    let _ = app.render_frame(painter, viewport, None);
    let counts = app.render_frame(painter, viewport, None);
    (app.active_snapshot().tick(), counts)
}

fn render_duel_scene(
    pack: Option<&RawAssetPack>,
    painter: &mut TinySkiaPainter,
    viewport: Viewport,
    ticks: u32,
    alpha: f32,
) -> (u64, BusyFrameCounts) {
    let mut app = ClientApp::new(0x4399, pack);
    app.start_selected_duel();
    app.session_mut().mouse_mut().set_mode(MouseMode::Classic);
    if std::env::var_os("TANK_DEMO_PORTRAIT").is_some() {
        // A made-up upright picture for seat 0, to check how a picked portrait looks.
        let (w, h) = (tank_client::portraits::PORTRAIT_W, tank_client::portraits::PORTRAIT_H);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let ring = ((x as i32 - 72).pow(2) + (y as i32 - 70).pow(2)) < 40 * 40;
                rgba.extend_from_slice(&if ring { [240, 190, 150, 255] } else { [(60 + y / 3) as u8, (90 + x / 3) as u8, 200, 255] });
            }
        }
        app.portrait_picked(tank_client::portraits::PortraitKey::Local(0), tank_net::stand_in_jpeg(w as u16, h as u16, 0), w, h, rgba);
    }

    // Warm cached maze & HUD layers at tick 0.
    let (init_cx, init_cy) = compute_duel_aim_css(viewport, app.session().snapshot(), 0);
    app.on_pointer_move(init_cx, init_cy, true, viewport);
    let _ = app.render_frame(painter, viewport, None);

    for t in 0..ticks {
        if t + 6 < ticks && !app.session().snapshot().tanks().iter().all(|tk| tk.alive) {
            app.session_mut().restart_round();
        }
        let (cx, cy) = compute_duel_aim_css(viewport, app.session().snapshot(), t);
        app.on_pointer_move(cx, cy, true, viewport);

        if t % 14 == 6 || t + 3 == ticks {
            app.on_pointer_down(cx, cy, 0, viewport);
            app.on_pointer_up(0);
        }
        app.session_mut().step_ticks_exact(1, viewport);
    }

    let sub_ms = f64::from(alpha.clamp(0.0, 0.99)) * 40.0;
    if sub_ms > 0.0 {
        let _ = app.session_mut().step_frame_ms(sub_ms, viewport);
    }

    let (final_cx, final_cy) = compute_duel_aim_css(viewport, app.session().snapshot(), ticks);
    app.on_pointer_move(final_cx, final_cy, true, viewport);
    let _ = app.render_frame(painter, viewport, None);
    let counts = app.render_frame(painter, viewport, None);
    (app.session().snapshot().tick(), counts)
}

fn render_victory_scene(
    pack: Option<&RawAssetPack>,
    painter: &mut TinySkiaPainter,
    viewport: Viewport,
) -> (u64, BusyFrameCounts) {
    let mut app = ClientApp::new(0x4399, pack);
    app.start_selected_duel();
    app.session_mut().mouse_mut().set_mode(MouseMode::Classic);

    // Warm frame at tick 0 latches initial [0, 0] scores in `HudTracker` so the `0 -> 1`
    // score increment upon entering `RoundPhase::Frozen` triggers the 6-puff score smoke!
    let _ = app.render_frame(painter, viewport, None);

    for step in 0..1500u32 {
        let phase = app.session().snapshot().phase();
        if matches!(phase, RoundPhase::Frozen { .. }) {
            break;
        }
        if matches!(phase, RoundPhase::Playing) {
            if let Some(laika) = app.session().snapshot().tanks().get(1).filter(|t| t.alive) {
                let (cx, cy) = world_to_css(
                    viewport,
                    app.session().snapshot(),
                    laika.pose.position.x,
                    laika.pose.position.y,
                );
                app.on_pointer_move(cx, cy, true, viewport);
            }
            if step < 600 && step % 36 == 0 {
                // Equip P1 with Shield (0) + BFS Homing Missile (5) and fire (Space) for deterministic kill.
                for code in ["Digit0", "Digit5", "Space"] {
                    let _ = app.on_key_event(code, true);
                    let _ = app.on_key_event(code, false);
                }
            }
        }
        app.session_mut().step_ticks_exact(1, viewport);
    }

    // Latch `HudTracker::smoke_start` on the first Frozen tick (`age = 0`), then advance 4 ticks
    // (`age = 4`) so the 6 rising score-increment smoke puffs expand visibly over the new score!
    let _ = app.render_frame(painter, viewport, None);
    if matches!(app.session().snapshot().phase(), RoundPhase::Frozen { .. }) {
        app.session_mut().step_ticks_exact(4, viewport);
    }
    let counts = app.render_frame(painter, viewport, None);
    (app.session().snapshot().tick(), counts)
}

struct StripPanelSpec {
    target_tick: u32,
    alpha: f32,
    label: &'static str,
}

fn compose_vfx_contact_sheet<F>(
    pack: Option<&RawAssetPack>,
    master: &mut TinySkiaPainter,
    mut battle: Battle,
    panels: &[StripPanelSpec; 8],
    mut step_driver: F,
) -> (u64, BusyFrameCounts)
where
    F: FnMut(u32, &mut Battle) -> Vec<TankInput>,
{
    let total_w = master.pixmap.width();
    let total_h = master.pixmap.height();
    master.clear(Rgba::rgb(0x1E222A));

    let cols = 4u32;
    let rows = 2u32;
    let cell_w = (total_w / cols).max(120);
    let cell_h = (total_h / rows).max(120);
    let header_h = 28u32;
    let body_h = cell_h.saturating_sub(header_h).max(64);
    let panel_vp = Viewport::from_backing_pixels(cell_w, body_h);

    let mut interpolator = Interpolator::new(&battle);
    let mut renderer = SceneRenderer::new(pack);
    renderer.update_vfx(interpolator.current());

    let names = ["红车P1", "绿车P2", "蓝车P3", "金车P4"];
    let opts = RenderOptions {
        player_names: &names,
        show_nameplates: false,
        show_probes: false,
        laika_status: None,
        laika_1v1_appearance: false,
        use_skin: pack.is_some(),
        max_bullets: 8,
        seat_extras: None,
        team_chat: None,
        portraits: None,
        bullet_trails: false,
        replay: false,
    };

    let mut cur_tick = 0u32;
    let mut last_counts = BusyFrameCounts::default();

    for (idx, spec) in panels.iter().enumerate() {
        while cur_tick < spec.target_tick {
            let next_t = cur_tick + 1;
            let inputs = step_driver(next_t, &mut battle);
            battle.step(&inputs).expect("valid strip battle step");
            interpolator.advance(&battle);
            renderer.update_vfx(interpolator.current());
            cur_tick = next_t;
        }

        let mut panel_painter = TinySkiaPainter::new_offscreen(
            cell_w,
            body_h,
            Rc::clone(&master.sprites),
            Rc::clone(&master.fonts),
        );
        // Warm cached static layers then render target frame.
        let frame_a = interpolator.frame_f32(spec.alpha);
        let _ = renderer.render(&mut panel_painter, panel_vp, frame_a, &opts);
        last_counts = renderer.render(&mut panel_painter, panel_vp, frame_a, &opts);

        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let ox = (col * cell_w) as f32;
        let oy = (row * cell_h) as f32;

        master.fill_rect(ox, oy, cell_w as f32, header_h as f32, Rgba::rgb(0x161920));
        master.draw_text(
            spec.label,
            ox + 10.0,
            oy + 14.0,
            TextStyle {
                size_px: 14.0,
                weight_bold: true,
                color: Rgba::rgb(0xF3F4F6),
                align: TextAlign::Left,
                baseline: TextBaseline::Middle,
            },
        );
        let paint = PixmapPaint {
            opacity: 1.0,
            blend_mode: BlendMode::SourceOver,
            quality: FilterQuality::Nearest,
        };
        master.pixmap.draw_pixmap(
            0,
            0,
            panel_painter.pixmap.as_ref(),
            &paint,
            Transform::from_translate(ox, oy + header_h as f32),
            None,
        );
        master.stroke_rect(
            ox + 0.5,
            oy + 0.5,
            cell_w as f32 - 1.0,
            cell_h as f32 - 1.0,
            Rgba::rgb(0x374151),
            StrokeStyle::solid(1.0),
        );
    }

    (battle.tick(), last_counts)
}

fn render_vfx_strip(
    kind: VfxStripKind,
    pack: Option<&RawAssetPack>,
    master: &mut TinySkiaPainter,
) -> (u64, BusyFrameCounts) {
    let settings = BattleSettings {
        max_bullets: 8,
        use_smooth_collision: true,
    };
    let idle = TankInput::default();
    let fire = TankInput {
        fire: true,
        ..idle
    };

    match kind {
        VfxStripKind::DeathRay => {
            // Classic 8x4 scale maze with two solid vertical walls at x=2 and x=5 so the Death Ray
            // pierces multiple walls while showing 3+ alternating counter-flowing plasma stripes!
            let mut passages = Vec::new();
            for x in 0..7u32 {
                if x != 1 && x != 4 {
                    passages.push((Cell::new(x, 1), Cell::new(x + 1, 1)));
                    passages.push((Cell::new(x, 2), Cell::new(x + 1, 2)));
                }
                passages.push((Cell::new(x, 3), Cell::new(x + 1, 3)));
                passages.push((Cell::new(x, 0), Cell::new(x + 1, 0)));
            }
            for y in 0..3u32 {
                passages.push((Cell::new(0, y), Cell::new(0, y + 1)));
                passages.push((Cell::new(5, y), Cell::new(5, y + 1)));
                passages.push((Cell::new(6, y), Cell::new(6, y + 1)));
                passages.push((Cell::new(7, y), Cell::new(7, y + 1)));
            }
            let maze = Maze::from_passages(8, 4, &passages).expect("death_ray strip maze");
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(1, 1)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(6, 2)).unwrap(), 270.0),
                TankPose::new(maze.cell_center(Cell::new(1, 3)).unwrap(), 90.0),
            ];
            let mut battle = Battle::new_with_options(
                maze,
                settings.with_crates(CrateSettings::new(0, 1.0)),
                &spawns,
            )
            .expect("death_ray battle");
            battle.debug_set_weapon(0, WeaponKind::DeathRay);

            let panels = [
                StripPanelSpec { target_tick: 8, alpha: 0.5, label: "1. 死光蓄力仅炮管伸缩 (t=8 a=0.5)" },
                StripPanelSpec { target_tick: 16, alpha: 0.0, label: "2. 出束首帧穿墙在墙下 (t=16 a=0.0)" },
                StripPanelSpec { target_tick: 20, alpha: 0.0, label: "3. 满宽双向渐变+穿墙电弧碎石 (t=20)" },
                StripPanelSpec { target_tick: 20, alpha: 0.5, label: "4. 120Hz 帧间流转 (t=20 a=0.5)" },
                StripPanelSpec { target_tick: 21, alpha: 0.0, label: "5. 击毁敌车圆烟+墙下黑边碎片 (t=21)" },
                StripPanelSpec { target_tick: 33, alpha: 0.25, label: "6. 持续穿墙电弧碎石 (t=33 a=0.25)" },
                StripPanelSpec { target_tick: 46, alpha: 0.0, label: "7. 收束首帧 (t=46 a=0.0)" },
                StripPanelSpec { target_tick: 46, alpha: 0.6, label: "8. 120Hz 平滑收束 (t=46 a=0.6)" },
            ];
            compose_vfx_contact_sheet(pack, master, battle, &panels, |t, _| {
                vec![if t == 1 { fire } else { idle }, idle, idle]
            })
        }
        VfxStripKind::Shield => {
            // Horizontal wall between (1,0)-(1,1) and (2,0)-(2,1) so P0's 8x8 shield hex grid
            // visibly extends UNDER the dark gray wall while P1 hits the shield twice!
            let passages = [
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
                (Cell::new(2, 0), Cell::new(3, 0)),
                (Cell::new(0, 1), Cell::new(1, 1)),
                (Cell::new(1, 1), Cell::new(2, 1)),
                (Cell::new(2, 1), Cell::new(3, 1)),
                (Cell::new(0, 0), Cell::new(0, 1)),
                (Cell::new(3, 0), Cell::new(3, 1)),
            ];
            let maze = Maze::from_passages(4, 2, &passages).expect("shield strip maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(CorePoint::new(1.25 * s, 0.56 * s), 90.0),
                // Green P2 hits P1's right shield hemisphere first; Blue P3 hits P1's left hemisphere second
                // on tick 29 so the 2nd hit triggers `targetSize = 0` and full collapse by tick 48!
                TankPose::new(CorePoint::new(3.18 * s, 0.44 * s), 258.0),
                TankPose::new(CorePoint::new(0.42 * s, 0.44 * s), 102.0),
            ];
            let mut battle = Battle::new_with_options(
                maze,
                settings.with_crates(CrateSettings::new(0, 1.0)),
                &spawns,
            )
            .expect("shield battle");
            battle.set_equipment(0, Some(EquipmentKind::Shield));

            let panels = [
                StripPanelSpec { target_tick: 12, alpha: 0.0, label: "1. 护盾展开单圆泡+零六边形 (t=12)" },
                StripPanelSpec { target_tick: 19, alpha: 0.5, label: "2. 满径35u纯红半透泡+白波 (t=19 a=0.5)" },
                StripPanelSpec { target_tick: 22, alpha: 0.0, label: "3. 第1击撞击点缺口+50红微粒 (t=22)" },
                StripPanelSpec { target_tick: 23, alpha: 0.5, label: "4. 120Hz 撞击缺口向内扩开 (t=23 a=0.5)" },
                StripPanelSpec { target_tick: 28, alpha: 0.0, label: "5. 第1层退去剩单层30%红泡 (t=28)" },
                StripPanelSpec { target_tick: 34, alpha: 0.0, label: "6. 第2击撞击缺口+开始收缩 (t=34)" },
                StripPanelSpec { target_tick: 38, alpha: 0.5, label: "7. 护盾泡收缩+白波淡出 (t=38 a=0.5)" },
                StripPanelSpec { target_tick: 48, alpha: 0.0, label: "8. 护盾泡完全消散零残留 (t=48)" },
            ];
            compose_vfx_contact_sheet(pack, master, battle, &panels, |t, _| {
                let p0 = TankInput {
                    forward: (6..=18).contains(&t),
                    ..idle
                };
                let p1 = if t == 15 { fire } else { idle };
                let p2 = if t == 28 { fire } else { idle };
                vec![p0, p1, p2]
            })
        }
        VfxStripKind::Toro => {
            let passages = [
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
                (Cell::new(2, 0), Cell::new(3, 0)),
                (Cell::new(0, 1), Cell::new(1, 1)),
                (Cell::new(1, 1), Cell::new(2, 1)),
                (Cell::new(2, 1), Cell::new(3, 1)),
                (Cell::new(0, 0), Cell::new(0, 1)),
                (Cell::new(3, 0), Cell::new(3, 1)),
            ];
            let maze = Maze::from_passages(4, 2, &passages).expect("toro strip maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(CorePoint::new(0.55 * s, 0.50 * s), 90.0),
                TankPose::new(CorePoint::new(2.90 * s, 0.50 * s), 270.0),
                // P2 angled toward bottom wall so it scrapes into the wall by tick 3..4!
                TankPose::new(CorePoint::new(1.00 * s, 1.52 * s), 135.0),
            ];
            let mut battle = Battle::new_with_options(
                maze,
                settings.with_crates(CrateSettings::new(0, 1.0)),
                &spawns,
            )
            .expect("toro battle");
            battle.set_equipment(0, Some(EquipmentKind::ElToro));

            let panels = [
                StripPanelSpec { target_tick: 4, alpha: 0.5, label: "1. 平地零灰尘 vs 下排蹭墙擦烟碎石 (t=4)" },
                StripPanelSpec { target_tick: 8, alpha: 0.0, label: "2. 蛮牛蓄力喷鼻灰烟 (t=8)" },
                StripPanelSpec { target_tick: 13, alpha: 0.5, label: "3. 蓄力末帧无牛角发光球 (t=13 a=0.5)" },
                StripPanelSpec { target_tick: 16, alpha: 0.0, label: "4. 冲锋履带纯色四边带 (t=16)" },
                StripPanelSpec { target_tick: 18, alpha: 0.25, label: "5. 车头反弹子弹10微粒 (t=18 a=0.25)" },
                StripPanelSpec { target_tick: 20, alpha: 0.5, label: "6. 120Hz 色带渐隐无蓝烟 (t=20 a=0.5)" },
                StripPanelSpec { target_tick: 23, alpha: 0.0, label: "7. 冲锋撞毁敌车爆炸 (t=23)" },
                StripPanelSpec { target_tick: 29, alpha: 0.0, label: "8. 冲锋结束碎片滑停渐隐 (t=29)" },
            ];
            compose_vfx_contact_sheet(pack, master, battle, &panels, |t, _| {
                let p0 = if t <= 4 {
                    TankInput { forward: true, ..idle }
                } else if t == 5 {
                    fire
                } else {
                    idle
                };
                let p1 = if t == 11 { fire } else { idle };
                let p2 = TankInput {
                    forward: t <= 16,
                    ..idle
                };
                vec![p0, p1, p2]
            })
        }
        VfxStripKind::RcLaser => {
            let passages = [
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
                (Cell::new(2, 0), Cell::new(3, 0)),
                (Cell::new(0, 1), Cell::new(1, 1)),
                (Cell::new(1, 1), Cell::new(2, 1)),
                (Cell::new(2, 1), Cell::new(3, 1)),
                (Cell::new(0, 0), Cell::new(0, 1)),
                (Cell::new(3, 0), Cell::new(3, 1)),
            ];
            let maze = Maze::from_passages(4, 2, &passages).expect("rc_laser strip maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(CorePoint::new(0.65 * s, 0.52 * s), 90.0),
                TankPose::new(CorePoint::new(0.65 * s, 1.50 * s), 90.0),
                TankPose::new(CorePoint::new(2.45 * s, 0.52 * s), 270.0),
                // P3 fires Homing angled (`215°`) so the missile bounces around the corridor and stays alive past tick 50 (`homing_active = true`)!
                TankPose::new(CorePoint::new(3.35 * s, 1.50 * s), 215.0),
            ];
            let mut battle = Battle::new_with_options(
                maze,
                settings.with_crates(CrateSettings::new(0, 1.0)),
                &spawns,
            )
            .expect("rc_laser battle");
            battle.debug_set_weapon(0, WeaponKind::RcMissile);
            battle.debug_set_weapon(1, WeaponKind::Laser);
            battle.debug_set_weapon(3, WeaponKind::Homing);

            let panels = [
                StripPanelSpec { target_tick: 2, alpha: 0.0, label: "1. 导弹发射15灰烟+瞄准线止于坦克 (t=2)" },
                StripPanelSpec { target_tick: 10, alpha: 0.5, label: "2. 车尾90度三波遥控扇形+薄尾烟 (t=10)" },
                StripPanelSpec { target_tick: 14, alpha: 0.0, label: "3. 激光出膛首帧 (t=14 a=0.0)" },
                StripPanelSpec { target_tick: 14, alpha: 0.35, label: "4. 激光 120Hz 平滑推进 (t=14 a=0.35)" },
                StripPanelSpec { target_tick: 14, alpha: 0.70, label: "5. 激光 120Hz 平滑推进 (t=14 a=0.70)" },
                StripPanelSpec { target_tick: 23, alpha: 0.0, label: "6. 遥控弹命中+扇形渐缩收拢 (t=23)" },
                StripPanelSpec { target_tick: 27, alpha: 0.5, label: "7. 遥控扇形10帧残影淡出 (t=27 a=0.5)" },
                StripPanelSpec { target_tick: 56, alpha: 0.0, label: "8. 追踪弹锁定后喷目标底盘色烟 (t=56)" },
            ];
            compose_vfx_contact_sheet(pack, master, battle, &panels, |t, _| {
                let p0 = if t == 1 {
                    fire
                } else if (8..=13).contains(&t) {
                    TankInput { right: t <= 10, left: t > 10, ..idle }
                } else {
                    idle
                };
                // P1 holds Aimer until tick 13, fires Laser on tick 13; P3 fires angled Homing on tick 3!
                let p1 = if t == 13 { fire } else { idle };
                let p3 = if t == 3 { fire } else { idle };
                vec![p0, p1, idle, p3]
            })
        }
        VfxStripKind::Explosions => {
            let passages = [
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
                (Cell::new(2, 0), Cell::new(3, 0)),
                (Cell::new(0, 1), Cell::new(1, 1)),
                (Cell::new(1, 1), Cell::new(2, 1)),
                (Cell::new(2, 1), Cell::new(3, 1)),
                (Cell::new(0, 0), Cell::new(0, 1)),
                (Cell::new(3, 0), Cell::new(3, 1)),
            ];
            let maze = Maze::from_passages(4, 2, &passages).expect("explosions strip maze");
            let s = maze.scale();
            let spawns = [
                TankPose::new(CorePoint::new(0.60 * s, 0.52 * s), 90.0),
                TankPose::new(CorePoint::new(1.60 * s, 1.50 * s), 90.0),
                TankPose::new(CorePoint::new(0.60 * s, 1.50 * s), 90.0),
                TankPose::new(CorePoint::new(3.25 * s, 0.52 * s), 270.0),
            ];
            let mut battle = Battle::new_with_options(
                maze,
                settings.with_crates(CrateSettings::new(3, 0.05)),
                &spawns,
            )
            .expect("explosions battle");
            battle.debug_set_weapon(1, WeaponKind::Gatling);
            battle.debug_set_weapon(2, WeaponKind::Mine);
            battle.debug_set_weapon(3, WeaponKind::Frag);

            let panels = [
                StripPanelSpec { target_tick: 2, alpha: 0.0, label: "1. 原色子弹/加特林出膛无枪口橙星 (t=2)" },
                StripPanelSpec { target_tick: 8, alpha: 0.5, label: "2. 地雷落定灰尘+无彩色预警圈 (t=8)" },
                StripPanelSpec { target_tick: 15, alpha: 0.0, label: "3. 破片弹空爆10圆烟+40破片无橙闪 (t=15)" },
                StripPanelSpec { target_tick: 19, alpha: 0.5, label: "4. 破片碰墙减速渐隐+箱子落地灰尘 (t=19)" },
                StripPanelSpec { target_tick: 25, alpha: 0.0, label: "5. 坦克击毁10黑圆烟+8黑边碎片 (t=25)" },
                StripPanelSpec { target_tick: 29, alpha: 0.5, label: "6. 碎片墙下旋转+顶层3px细黑烟 (t=29)" },
                StripPanelSpec { target_tick: 90, alpha: 0.0, label: "7. 加特林超时10小烟团poof (t=90)" },
                StripPanelSpec { target_tick: 253, alpha: 0.0, label: "8. 普通子弹超时20黑烟团poof (t=253)" },
            ];
            compose_vfx_contact_sheet(pack, master, battle, &panels, |t, b| {
                if t == 24 {
                    b.debug_set_weapon(0, WeaponKind::Laser);
                }
                let p0 = if t == 1 || t == 3 || t == 25 { fire } else { idle };
                let p1 = if (1..=6).contains(&t) { fire } else { idle };
                let p2 = if t == 1 { fire } else { idle };
                let p3 = if t == 2 || t == 14 { fire } else { idle };
                vec![p0, p1, p2, p3]
            })
        }
    }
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

    let viewport = Viewport::compute(args.width as f32 / args.dpr, args.height as f32 / args.dpr, args.dpr, args.dpr);
    let mut painter = TinySkiaPainter::new(args.width, args.height);

    let (label_name, final_tick, counts) = if let Some(strip) = args.vfx_strip {
        let (t, c) = render_vfx_strip(strip, pack.as_ref(), &mut painter);
        (strip.name(), t, c)
    } else {
        let (t, c) = match args.scene {
            SceneKind::Busy => {
                render_busy_scene(pack.as_ref(), &mut painter, viewport, args.ticks, args.alpha)
            }
            SceneKind::Menu => render_menu_scene(pack.as_ref(), &mut painter, viewport),
            SceneKind::Multi8p => {
                render_multi_8p_scene(pack.as_ref(), &mut painter, viewport, args.ticks)
            }
            SceneKind::Settings => render_settings_scene(pack.as_ref(), &mut painter, viewport),
            SceneKind::ReplayBar => {
                render_replay_bar_scene(pack.as_ref(), &mut painter, viewport, args.ticks)
            }
            SceneKind::TouchMobile => {
                render_touch_mobile_scene(pack.as_ref(), &mut painter, viewport, args.ticks)
            }
            SceneKind::Duel => {
                render_duel_scene(pack.as_ref(), &mut painter, viewport, args.ticks, args.alpha)
            }
            SceneKind::Victory => render_victory_scene(pack.as_ref(), &mut painter, viewport),
            SceneKind::ReplayFile => {
                let path = args.replay.as_ref().ok_or("--scene replay_file needs --replay <file.ttrep>")?;
                let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
                render_replay_file_scene(pack.as_ref(), &mut painter, viewport, &bytes, args.ticks)?
            }
        };
        (args.scene.name(), t, c)
    };

    painter.save_png(&args.out_path)?;
    println!(
        "[render_png] saved {}x{} PNG (mode={}, tick={}, font={}) -> {}",
        args.width,
        args.height,
        label_name,
        final_tick,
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
