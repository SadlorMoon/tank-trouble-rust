//! 声明式视觉主题包（纯只读渲染配置，严禁触碰物理与判定框）。
//!
//! 零额外外部依赖：内置极简严格 JSON 扁平键值解析器，同时支持从 `themes/*.json`
//! 或任意本地 JSON 文件加载，并内嵌 4 套官方主题作为随时可用的兜底包。

use std::fs;
use std::path::{Path, PathBuf};

const EMBED_CLASSIC_4399: &str = include_str!("../../../themes/classic_4399.json");
const EMBED_NEON_CYBER: &str = include_str!("../../../themes/neon_cyber.json");
const EMBED_TACTICAL_BLUEPRINT: &str = include_str!("../../../themes/tactical_blueprint.json");
const EMBED_ESPORTS_CONTRAST: &str = include_str!("../../../themes/esports_contrast.json");

pub const BUILTIN_THEME_IDS: [&str; 4] = [
    "classic_4399",
    "neon_cyber",
    "tactical_blueprint",
    "esports_contrast",
];

/// 纯声明式渲染主题。所有字段仅影响颜色、网格与发光表现，绝不影响物理/命中判定。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisualTheme {
    pub id: String,
    pub name: String,
    pub page_bg: u32,
    pub arena_bg: u32,
    pub floor: u32,
    pub wall: u32,
    pub wall_border: u32,
    pub wall_glow: Option<u32>,
    pub wall_glow_alpha: u8,
    pub grid_line: Option<u32>,
    pub grid_alpha: u8,
    pub bullet_outline: u32,
    pub sidebar_bg: u32,
    pub sidebar_card: u32,
    pub sidebar_card_dead: u32,
    pub sidebar_border: u32,
    pub sidebar_accent: u32,
    pub sidebar_highlight: u32,
    pub invuln_ring: u32,
    pub invuln_inner: u32,
    pub airdrop_ring: u32,
    pub airdrop_crate: u32,
    pub storm_tint: u32,
    pub storm_border: u32,
    pub electro_primary: u32,
    pub electro_secondary: u32,
    pub tank_accent_boost: bool,
    pub tank_ring_glow: bool,
    pub high_contrast_bullets: bool,
}

impl Default for VisualTheme {
    fn default() -> Self {
        Self::classic_4399()
    }
}

impl VisualTheme {
    /// 默认经典 4399 主题：与原版像素 100% 保持一致。
    pub fn classic_4399() -> Self {
        Self {
            id: "classic_4399".to_string(),
            name: "经典 4399".to_string(),
            page_bg: 0xFFFFFF,
            arena_bg: 0x111722,
            floor: 0xE6E6E6,
            wall: 0x4D4D4D,
            wall_border: 0x000000,
            wall_glow: None,
            wall_glow_alpha: 0,
            grid_line: None,
            grid_alpha: 0,
            bullet_outline: 0x111111,
            sidebar_bg: 0x111722,
            sidebar_card: 0x1B2636,
            sidebar_card_dead: 0x141A24,
            sidebar_border: 0x263244,
            sidebar_accent: 0x0284C7,
            sidebar_highlight: 0x38BDF8,
            invuln_ring: 0xFACC15,
            invuln_inner: 0x38BDF8,
            airdrop_ring: 0xF59E0B,
            airdrop_crate: 0xFACC15,
            storm_tint: 0x991B1B,
            storm_border: 0xF43F5E,
            electro_primary: 0x22D3EE,
            electro_secondary: 0xA855F7,
            tank_accent_boost: false,
            tank_ring_glow: false,
            high_contrast_bullets: false,
        }
    }

    #[allow(dead_code)]
    pub fn is_classic_default(&self) -> bool {
        self.id == "classic_4399"
    }

    /// 计算用于渲染缓存键（`ArenaKey` / 侧边栏缓存）的确定性 64 位哈希。
    pub fn cache_hash(&self) -> u64 {
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0100_0000_01b3;
        let mut h = OFFSET;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(PRIME);
        };
        for &b in self.id.as_bytes() {
            mix(u64::from(b));
        }
        for v in [
            self.page_bg,
            self.arena_bg,
            self.floor,
            self.wall,
            self.wall_border,
            self.wall_glow.unwrap_or(0xFFFF_FFFF),
            u32::from(self.wall_glow_alpha),
            self.grid_line.unwrap_or(0xFFFF_FFFF),
            u32::from(self.grid_alpha),
            self.bullet_outline,
            self.sidebar_bg,
            self.sidebar_card,
            self.sidebar_card_dead,
            self.sidebar_border,
            self.sidebar_accent,
            self.sidebar_highlight,
            self.invuln_ring,
            self.invuln_inner,
            self.airdrop_ring,
            self.airdrop_crate,
            self.storm_tint,
            self.storm_border,
            self.electro_primary,
            self.electro_secondary,
            u32::from(self.tank_accent_boost),
            u32::from(self.tank_ring_glow),
            u32::from(self.high_contrast_bullets),
        ] {
            mix(u64::from(v));
        }
        h
    }

    /// 从扁平 JSON 字符串解析声明式主题（未指定字段继承 `classic_4399` 默认值）。
    pub fn from_json_str(input: &str) -> Result<Self, String> {
        let pairs = parse_flat_json_object(input)?;
        let mut theme = Self::classic_4399();
        for (key, val) in pairs {
            match key.as_str() {
                "id" => theme.id = val.as_string(&key)?,
                "name" => theme.name = val.as_string(&key)?,
                "page_bg" => theme.page_bg = val.as_rgb(&key)?,
                "arena_bg" => theme.arena_bg = val.as_rgb(&key)?,
                "floor" => theme.floor = val.as_rgb(&key)?,
                "wall" => theme.wall = val.as_rgb(&key)?,
                "wall_border" => theme.wall_border = val.as_rgb(&key)?,
                "wall_glow" => theme.wall_glow = val.as_opt_rgb(&key)?,
                "wall_glow_alpha" => theme.wall_glow_alpha = val.as_u8(&key)?,
                "grid_line" => theme.grid_line = val.as_opt_rgb(&key)?,
                "grid_alpha" => theme.grid_alpha = val.as_u8(&key)?,
                "bullet_outline" => theme.bullet_outline = val.as_rgb(&key)?,
                "sidebar_bg" => theme.sidebar_bg = val.as_rgb(&key)?,
                "sidebar_card" => theme.sidebar_card = val.as_rgb(&key)?,
                "sidebar_card_dead" => theme.sidebar_card_dead = val.as_rgb(&key)?,
                "sidebar_border" => theme.sidebar_border = val.as_rgb(&key)?,
                "sidebar_accent" => theme.sidebar_accent = val.as_rgb(&key)?,
                "sidebar_highlight" => theme.sidebar_highlight = val.as_rgb(&key)?,
                "invuln_ring" => theme.invuln_ring = val.as_rgb(&key)?,
                "invuln_inner" => theme.invuln_inner = val.as_rgb(&key)?,
                "airdrop_ring" => theme.airdrop_ring = val.as_rgb(&key)?,
                "airdrop_crate" => theme.airdrop_crate = val.as_rgb(&key)?,
                "storm_tint" => theme.storm_tint = val.as_rgb(&key)?,
                "storm_border" => theme.storm_border = val.as_rgb(&key)?,
                "electro_primary" => theme.electro_primary = val.as_rgb(&key)?,
                "electro_secondary" => theme.electro_secondary = val.as_rgb(&key)?,
                "tank_accent_boost" => theme.tank_accent_boost = val.as_bool(&key)?,
                "tank_ring_glow" => theme.tank_ring_glow = val.as_bool(&key)?,
                "high_contrast_bullets" => theme.high_contrast_bullets = val.as_bool(&key)?,
                _ => {}
            }
        }
        Ok(theme)
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("读取主题文件 {} 失败: {e}", path.display()))?;
        Self::from_json_str(&text)
    }

    pub fn load_builtin(id: &str) -> Result<Self, String> {
        let canonical = normalize_theme_alias(id);
        // 优先从工作区 themes/<id>.json 读取，方便用户热修改 JSON；找不到则回退内嵌版本。
        let disk_candidates = [
            PathBuf::from("themes").join(format!("{canonical}.json")),
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../themes")
                .join(format!("{canonical}.json")),
        ];
        for path in &disk_candidates {
            if path.is_file() {
                if let Ok(theme) = Self::from_file(path) {
                    return Ok(theme);
                }
            }
        }
        let embedded = match canonical {
            "classic_4399" => EMBED_CLASSIC_4399,
            "neon_cyber" => EMBED_NEON_CYBER,
            "tactical_blueprint" => EMBED_TACTICAL_BLUEPRINT,
            "esports_contrast" => EMBED_ESPORTS_CONTRAST,
            _ => return Err(format!("未知主题名: {id}")),
        };
        Self::from_json_str(embedded)
    }

    /// 解析 CLI `--theme <name|path.json>` 参数。
    pub fn load_from_spec(spec: &str) -> Result<Self, String> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Ok(Self::classic_4399());
        }
        let direct = Path::new(trimmed);
        if direct.is_file() {
            return Self::from_file(direct);
        }
        let in_themes = PathBuf::from("themes").join(trimmed);
        if in_themes.is_file() {
            return Self::from_file(&in_themes);
        }
        let stem = trimmed.strip_suffix(".json").unwrap_or(trimmed);
        Self::load_builtin(stem)
    }
}

fn normalize_theme_alias(raw: &str) -> &str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "classic" | "classic_4399" | "4399" | "default" => "classic_4399",
        "neon" | "neon_cyber" | "cyber" => "neon_cyber",
        "blueprint" | "tactical" | "tactical_blueprint" => "tactical_blueprint",
        "esports" | "contrast" | "esports_contrast" => "esports_contrast",
        _ => raw.trim(),
    }
}

/// 主题轮换管理器（支持 `F6` 实时无缝切换全部内置主题 + 可选外部自定义主题）。
pub struct ThemeRegistry {
    themes: Vec<VisualTheme>,
    active_idx: usize,
}

impl Default for ThemeRegistry {
    fn default() -> Self {
        Self::new(None)
    }
}

impl ThemeRegistry {
    pub fn new(initial_spec: Option<&str>) -> Self {
        let mut themes: Vec<VisualTheme> = BUILTIN_THEME_IDS
            .iter()
            .map(|id| VisualTheme::load_builtin(id).unwrap_or_else(|_| VisualTheme::classic_4399()))
            .collect();
        let mut active_idx = 0usize;
        if let Some(spec) = initial_spec {
            match VisualTheme::load_from_spec(spec) {
                Ok(loaded) => {
                    if let Some(pos) = themes.iter().position(|t| t.id == loaded.id) {
                        themes[pos] = loaded;
                        active_idx = pos;
                    } else {
                        active_idx = themes.len();
                        themes.push(loaded);
                    }
                }
                Err(err) => {
                    eprintln!("加载主题 '{spec}' 失败（将回退经典 4399）: {err}");
                }
            }
        }
        Self { themes, active_idx }
    }

    pub fn active(&self) -> &VisualTheme {
        &self.themes[self.active_idx]
    }

    pub fn cycle_next(&mut self) -> &VisualTheme {
        self.active_idx = (self.active_idx + 1) % self.themes.len();
        &self.themes[self.active_idx]
    }
}

#[derive(Debug, Clone)]
enum JsonVal {
    Str(String),
    Num(i64),
    Bool(bool),
    Null,
}

impl JsonVal {
    fn as_string(&self, key: &str) -> Result<String, String> {
        match self {
            Self::Str(s) => Ok(s.clone()),
            _ => Err(format!("字段 '{key}' 期望字符串")),
        }
    }

    fn as_bool(&self, key: &str) -> Result<bool, String> {
        match self {
            Self::Bool(b) => Ok(*b),
            _ => Err(format!("字段 '{key}' 期望布尔值")),
        }
    }

    fn as_u8(&self, key: &str) -> Result<u8, String> {
        match self {
            Self::Num(n) if (0..=255).contains(n) => Ok(*n as u8),
            _ => Err(format!("字段 '{key}' 期望 0..=255 整数")),
        }
    }

    fn as_rgb(&self, key: &str) -> Result<u32, String> {
        match self {
            Self::Str(s) => parse_hex_rgb(s).ok_or_else(|| format!("字段 '{key}' 无效颜色值: {s}")),
            Self::Num(n) if (0..=0xFF_FFFF).contains(n) => Ok(*n as u32),
            _ => Err(format!("字段 '{key}' 期望 #RRGGBB 颜色字符串")),
        }
    }

    fn as_opt_rgb(&self, key: &str) -> Result<Option<u32>, String> {
        match self {
            Self::Null => Ok(None),
            Self::Str(s) if s.is_empty() || s.eq_ignore_ascii_case("none") => Ok(None),
            _ => self.as_rgb(key).map(Some),
        }
    }
}

fn parse_hex_rgb(raw: &str) -> Option<u32> {
    let s = raw.trim();
    let hex = s
        .strip_prefix('#')
        .or_else(|| s.strip_prefix("0x"))
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        let trimmed = input.strip_prefix('\u{feff}').unwrap_or(input);
        Self {
            bytes: trimmed.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), String> {
        self.skip_ws();
        match self.peek() {
            Some(b) if b == expected => {
                self.pos += 1;
                Ok(())
            }
            other => Err(format!(
                "JSON 偏移 {} 期望 '{}'，实际 {:?}",
                self.pos, expected as char, other
            )),
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err("JSON 字符串转义未闭合".to_string());
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err("JSON \\u 转义长度不足".to_string());
                        }
                        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                            .map_err(|_| "无效 \\u 转义".to_string())?;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| format!("无效 \\u{hex}"))?;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                        self.pos += 4;
                    }
                    other => return Err(format!("不支持的 JSON 转义: \\{}", other as char)),
                }
            } else {
                // 处理完整 UTF-8 字符（包括中文主题名）
                let start = self.pos - 1;
                let rest = std::str::from_utf8(&self.bytes[start..])
                    .map_err(|_| "主题 JSON 包含无效 UTF-8 字节".to_string())?;
                let ch = rest
                    .chars()
                    .next()
                    .ok_or_else(|| "JSON 字符串意外结束".to_string())?;
                out.push(ch);
                self.pos = start + ch.len_utf8();
            }
        }
        Err("JSON 字符串缺少闭合引号".to_string())
    }

    fn parse_value(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'"') => self.parse_string().map(JsonVal::Str),
            Some(b't') if self.bytes[self.pos..].starts_with(b"true") => {
                self.pos += 4;
                Ok(JsonVal::Bool(true))
            }
            Some(b'f') if self.bytes[self.pos..].starts_with(b"false") => {
                self.pos += 5;
                Ok(JsonVal::Bool(false))
            }
            Some(b'n') if self.bytes[self.pos..].starts_with(b"null") => {
                self.pos += 4;
                Ok(JsonVal::Null)
            }
            Some(b'-' | b'0'..=b'9') => {
                let start = self.pos;
                if self.bytes[self.pos] == b'-' {
                    self.pos += 1;
                }
                while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                    self.pos += 1;
                }
                let text = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "无效整数".to_string())?;
                let n = text
                    .parse::<i64>()
                    .map_err(|_| format!("解析整数失败: {text}"))?;
                Ok(JsonVal::Num(n))
            }
            other => Err(format!("JSON 偏移 {} 意外值标记: {:?}", self.pos, other)),
        }
    }
}

fn parse_flat_json_object(input: &str) -> Result<Vec<(String, JsonVal)>, String> {
    let mut parser = JsonParser::new(input);
    parser.expect_byte(b'{')?;
    let mut pairs = Vec::new();
    parser.skip_ws();
    if parser.peek() == Some(b'}') {
        parser.pos += 1;
    } else {
        loop {
            let key = parser.parse_string()?;
            parser.expect_byte(b':')?;
            let val = parser.parse_value()?;
            pairs.push((key, val));
            parser.skip_ws();
            match parser.peek() {
                Some(b',') => {
                    parser.pos += 1;
                    parser.skip_ws();
                    if parser.peek() == Some(b'}') {
                        parser.pos += 1;
                        break;
                    }
                }
                Some(b'}') => {
                    parser.pos += 1;
                    break;
                }
                other => {
                    return Err(format!(
                        "JSON 偏移 {} 期望 ',' 或 '}}'，实际 {:?}",
                        parser.pos, other
                    ));
                }
            }
        }
    }
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(format!("JSON 偏移 {} 存在多余尾部内容", parser.pos));
    }
    Ok(pairs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_four_builtin_theme_files_parse_cleanly() {
        let manifest_themes = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        for id in BUILTIN_THEME_IDS {
            let path = manifest_themes.join(format!("{id}.json"));
            assert!(path.is_file(), "missing theme file: {}", path.display());
            let from_disk = VisualTheme::from_file(&path).unwrap();
            let from_builtin = VisualTheme::load_builtin(id).unwrap();
            assert_eq!(from_disk, from_builtin);
            assert_eq!(from_disk.id, id);
            assert!(!from_disk.name.is_empty());
        }

        // 确认经典 4399 主题与精确像素常量完全吻合
        let classic = VisualTheme::load_builtin("classic_4399").unwrap();
        assert_eq!(classic, VisualTheme::classic_4399());
        assert_eq!(classic.page_bg, 0xFFFFFF);
        assert_eq!(classic.floor, 0xE6E6E6);
        assert_eq!(classic.wall, 0x4D4D4D);
        assert_eq!(classic.wall_border, 0x000000);
        assert_eq!(classic.wall_glow, None);
        assert_eq!(classic.grid_line, None);
        assert!(!classic.tank_accent_boost);
        assert!(!classic.tank_ring_glow);
        assert!(!classic.high_contrast_bullets);
    }

    #[test]
    fn theme_registry_cycles_all_themes_and_resolves_aliases() {
        let mut reg = ThemeRegistry::new(Some("neon"));
        assert_eq!(reg.active().id, "neon_cyber");
        assert_eq!(reg.cycle_next().id, "tactical_blueprint");
        assert_eq!(reg.cycle_next().id, "esports_contrast");
        assert_eq!(reg.cycle_next().id, "classic_4399");
        assert_eq!(reg.cycle_next().id, "neon_cyber");
    }
}
