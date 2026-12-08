//! Shared process-wide TTF font bytes and `ttf_parser::OutlineBuilder` for all desktop UI layers
//! (`menus.rs`, `spectator_hud.rs`, and `render/hud.rs`), avoiding reading ~20 MB CJK font files 3+ times.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::{env, fs};

use tiny_skia::{Path, PathBuilder};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

static REGULAR_FONT: OnceLock<Option<Arc<[u8]>>> = OnceLock::new();
static BOLD_FONT: OnceLock<Option<Arc<[u8]>>> = OnceLock::new();

fn candidate_paths(bold_first: bool) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(windows) = env::var_os("WINDIR") {
        let fonts = PathBuf::from(windows).join("Fonts");
        let list: &[&str] = if bold_first {
            &["msyhbd.ttc", "simhei.ttf", "msyh.ttc", "simsun.ttc"]
        } else {
            &["msyh.ttc", "msyh.ttf", "msyhbd.ttc", "simhei.ttf", "simsun.ttc"]
        };
        paths.extend(list.iter().map(|file| fonts.join(file)));
    }
    if bold_first {
        paths.extend([
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        ]);
    } else {
        paths.extend([
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"),
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        ]);
    }
    paths
}

fn load_first_valid(paths: Vec<PathBuf>) -> Option<Arc<[u8]>> {
    paths.into_iter().find_map(|path| {
        let data = fs::read(path).ok()?;
        Face::parse(&data, 0).ok()?;
        Some(Arc::<[u8]>::from(data))
    })
}

/// Shared regular CJK/ASCII system font bytes (loaded once per process).
pub fn regular_font_bytes() -> Option<Arc<[u8]>> {
    REGULAR_FONT
        .get_or_init(|| load_first_valid(candidate_paths(false)))
        .clone()
}

/// Shared bold CJK/ASCII system font bytes (loaded once per process; falls back to regular).
pub fn bold_font_bytes() -> Option<Arc<[u8]>> {
    BOLD_FONT
        .get_or_init(|| load_first_valid(candidate_paths(true)).or_else(regular_font_bytes))
        .clone()
}

/// Unified `ttf_parser::OutlineBuilder` producing normalized `tiny_skia::Path` outlines.
struct ScaledOutline {
    path: PathBuilder,
    sx: f32,
    sy: f32,
}

impl OutlineBuilder for ScaledOutline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(x * self.sx, y * self.sy);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(x * self.sx, y * self.sy);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.path
            .quad_to(a * self.sx, b * self.sy, x * self.sx, y * self.sy);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.path.cubic_to(
            a * self.sx,
            b * self.sy,
            c * self.sx,
            d * self.sy,
            x * self.sx,
            y * self.sy,
        );
    }
    fn close(&mut self) {
        self.path.close();
    }
}

/// Outlines `gid` scaled by `factor` (and Y-flipped when `flip_y` is true).
pub fn outline_glyph(face: &Face<'_>, gid: GlyphId, factor: f32, flip_y: bool) -> Option<Path> {
    let mut builder = ScaledOutline {
        path: PathBuilder::new(),
        sx: factor,
        sy: if flip_y { -factor } else { factor },
    };
    face.outline_glyph(gid, &mut builder);
    builder.path.finish()
}
