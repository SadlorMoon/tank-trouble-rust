//! Community Mod registry (`mods/`): dynamic discovery, schema validation, and path-traversal-safe asset resolution.
//!
//! Supported layout under `<repo_or_exe_root>/mods/`:
//! - `mods/skins/<id>/pack.json` (+ `manifest.json` + PNG/WebP sprites)
//! - `mods/sounds/<id>/pack.json` (+ `manifest.json` + WAV/OGG/MP3 clips)
//! - `mods/maps/<id>/map.json` (custom maze passages, spawns, and no-crate cells)
//! - `mods/vfx/<id>/vfx.json` (declarative VFX color/scale overrides)
//! - `mods/bots/<id>/bot.json` (host-private subprocess bots; NEVER served over HTTP)

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::bots::{self, BOT_CATALOG};
use crate::telemetry::push_json_escaped;

pub const BUILTIN_PACK_ID: &str = "4399_original";
pub const BUILTIN_VFX_ID: &str = "classic";
pub const MAX_MOD_ID_LEN: usize = 64;
pub const MIN_MAP_DIM: u32 = 2;
pub const MAX_MAP_DIM: u32 = 32;
pub const MAX_MOD_JSON_BYTES: u64 = 1024 * 1024; // 1 MiB safety limit for metadata/map JSON

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModPackEntry {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub builtin: bool,
    pub base_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapModEntry {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub builtin: bool,
    pub base_url: String,
    pub width: u32,
    pub height: u32,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VfxModEntry {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub builtin: bool,
    pub base_url: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityBotMod {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub command: Vec<String>,
    pub working_dir: PathBuf,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotModEntry {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub builtin: bool,
    pub base_url: String,
    pub kind: u8,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModsCatalog {
    pub skins: Vec<ModPackEntry>,
    pub sounds: Vec<ModPackEntry>,
    pub maps: Vec<MapModEntry>,
    pub vfx: Vec<VfxModEntry>,
    pub bots: Vec<BotModEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapLoadError {
    Forbidden,
    NotFound,
    Invalid(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModAssetError {
    Forbidden,
    NotFound,
}

/// Validates a community mod folder slug: `[a-zA-Z0-9_-]+`, rejecting empty strings,
/// leading `_` (such as `_templates`), leading `.` (hidden dirs / `..`), slashes, and overlong IDs.
pub fn is_valid_mod_id(id: &str) -> bool {
    if id.is_empty() || id.len() > MAX_MOD_ID_LEN {
        return false;
    }
    if id.starts_with('_') || id.starts_with('.') {
        return false;
    }
    id.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Dynamically scans `<repo_root>/mods/` and returns all built-in + valid community mods.
/// Missing `mods/` directories are treated gracefully and simply return the built-in defaults.
pub fn scan_mods(repo_root: &Path) -> ModsCatalog {
    let mut skins = vec![ModPackEntry {
        id: BUILTIN_PACK_ID.to_string(),
        name: "4399 原版经典".to_string(),
        author: "Pure 4399".to_string(),
        version: "4.0".to_string(),
        description: "原版 4399 TankTrouble v4.0 经典提取贴图包".to_string(),
        builtin: true,
        base_url: "/assets/skins".to_string(),
    }];

    let mut sounds = vec![ModPackEntry {
        id: BUILTIN_PACK_ID.to_string(),
        name: "4399 原版音效".to_string(),
        author: "Pure 4399".to_string(),
        version: "4.0".to_string(),
        description: "原版 4399 TankTrouble v4.0 30 条经典音效包".to_string(),
        builtin: true,
        base_url: "/assets/sounds".to_string(),
    }];

    let mut vfx = vec![VfxModEntry {
        id: BUILTIN_VFX_ID.to_string(),
        name: "4399 原版特效".to_string(),
        author: "Pure 4399".to_string(),
        version: "4.0".to_string(),
        description: "原版 4399 像素粒子、激光、护盾与爆炸特效".to_string(),
        builtin: true,
        base_url: String::new(),
        url: String::new(),
    }];

    let mut maps = Vec::new();

    if let Ok(mods_root) = fs::canonicalize(repo_root.join("mods")) {
        if mods_root.is_dir() {
            skins.extend(scan_pack_kind(&mods_root, "skins"));
            sounds.extend(scan_pack_kind(&mods_root, "sounds"));
            maps.extend(scan_maps(&mods_root));
            vfx.extend(scan_vfx(&mods_root));
        }
    }

    let bots = bots::list_all_bots(repo_root)
        .into_iter()
        .map(|spec| BotModEntry {
            id: spec.id,
            name: spec.name,
            author: spec.author,
            version: spec.version,
            description: spec.desc,
            builtin: spec.builtin,
            // Bot code is strictly private to the host and never exposed over HTTP.
            base_url: String::new(),
            kind: spec.kind,
            available: spec.available,
        })
        .collect();

    ModsCatalog {
        skins,
        sounds,
        maps,
        vfx,
        bots,
    }
}

/// Serializes the dynamically scanned mod catalog for `GET /api/mods`.
pub fn mods_catalog_json(repo_root: &Path) -> String {
    let catalog = scan_mods(repo_root);
    let mut out = String::with_capacity(1024);
    out.push_str("{\"skins\":[");
    for (idx, item) in catalog.skins.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        push_pack_entry_json(&mut out, item);
    }
    out.push_str("],\"sounds\":[");
    for (idx, item) in catalog.sounds.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        push_pack_entry_json(&mut out, item);
    }
    out.push_str("],\"maps\":[");
    for (idx, item) in catalog.maps.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        push_json_escaped(&mut out, &item.id);
        out.push_str(",\"name\":");
        push_json_escaped(&mut out, &item.name);
        out.push_str(",\"author\":");
        push_json_escaped(&mut out, &item.author);
        out.push_str(",\"version\":");
        push_json_escaped(&mut out, &item.version);
        out.push_str(",\"description\":");
        push_json_escaped(&mut out, &item.description);
        let _ = write!(out, ",\"builtin\":{},\"base_url\":", item.builtin);
        push_json_escaped(&mut out, &item.base_url);
        let _ = write!(out, ",\"width\":{},\"height\":{},\"url\":", item.width, item.height);
        push_json_escaped(&mut out, &item.url);
        out.push('}');
    }
    out.push_str("],\"vfx\":[");
    for (idx, item) in catalog.vfx.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        push_json_escaped(&mut out, &item.id);
        out.push_str(",\"name\":");
        push_json_escaped(&mut out, &item.name);
        out.push_str(",\"author\":");
        push_json_escaped(&mut out, &item.author);
        out.push_str(",\"version\":");
        push_json_escaped(&mut out, &item.version);
        out.push_str(",\"description\":");
        push_json_escaped(&mut out, &item.description);
        let _ = write!(out, ",\"builtin\":{},\"base_url\":", item.builtin);
        push_json_escaped(&mut out, &item.base_url);
        out.push_str(",\"url\":");
        push_json_escaped(&mut out, &item.url);
        out.push('}');
    }
    out.push_str("],\"bots\":[");
    for (idx, item) in catalog.bots.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        push_json_escaped(&mut out, &item.id);
        out.push_str(",\"name\":");
        push_json_escaped(&mut out, &item.name);
        out.push_str(",\"author\":");
        push_json_escaped(&mut out, &item.author);
        out.push_str(",\"version\":");
        push_json_escaped(&mut out, &item.version);
        out.push_str(",\"description\":");
        push_json_escaped(&mut out, &item.description);
        let _ = write!(out, ",\"builtin\":{},\"base_url\":", item.builtin);
        push_json_escaped(&mut out, &item.base_url);
        let _ = write!(out, ",\"kind\":{},\"available\":{}}}", item.kind, item.available);
    }
    out.push_str("]}");
    out
}

fn push_pack_entry_json(out: &mut String, item: &ModPackEntry) {
    out.push_str("{\"id\":");
    push_json_escaped(out, &item.id);
    out.push_str(",\"name\":");
    push_json_escaped(out, &item.name);
    out.push_str(",\"author\":");
    push_json_escaped(out, &item.author);
    out.push_str(",\"version\":");
    push_json_escaped(out, &item.version);
    out.push_str(",\"description\":");
    push_json_escaped(out, &item.description);
    let _ = write!(out, ",\"builtin\":{},\"base_url\":", item.builtin);
    push_json_escaped(out, &item.base_url);
    out.push('}');
}

/// Discovers valid community bots under `<repo_root>/mods/bots/<id>/bot.json`,
/// resolving relative script arguments safely against each bot's folder.
pub fn discover_community_bots(repo_root: &Path) -> Vec<CommunityBotMod> {
    let Ok(mods_root) = fs::canonicalize(repo_root.join("mods")) else {
        return Vec::new();
    };
    let bots_root = mods_root.join("bots");
    let Ok(bots_root_canon) = fs::canonicalize(&bots_root) else {
        return Vec::new();
    };
    if !bots_root_canon.starts_with(&mods_root) || !bots_root_canon.is_dir() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (id, mod_dir) in list_valid_mod_subdirs(&mods_root, &bots_root_canon) {
        if BOT_CATALOG.iter().any(|b| b.id.eq_ignore_ascii_case(&id)) {
            continue;
        }
        let Some(val) = read_mod_json(&mod_dir, "bot.json") else {
            continue;
        };
        let Some(obj) = val.as_object() else {
            continue;
        };
        let Some(raw_cmd) = obj.get("command").and_then(Value::as_array) else {
            continue;
        };
        if raw_cmd.is_empty() {
            continue;
        }
        let mut raw_args = Vec::with_capacity(raw_cmd.len());
        let mut valid_cmd = true;
        for item in raw_cmd {
            match item.as_str().map(str::trim) {
                Some(s) if !s.is_empty() && !s.contains('\0') => raw_args.push(s.to_string()),
                _ => {
                    valid_cmd = false;
                    break;
                }
            }
        }
        if !valid_cmd {
            continue;
        }

        let Some((resolved_cmd, available)) = resolve_bot_command(&mod_dir, &raw_args) else {
            continue;
        };

        let (name, author, version, description) = extract_common_meta(obj, &id);
        out.push(CommunityBotMod {
            id,
            name,
            author,
            version,
            description,
            command: resolved_cmd,
            working_dir: mod_dir,
            available,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Loads and validates `mods/maps/<id>/map.json` for `GET /api/mods/maps/<id>`.
pub fn load_validated_map_json(repo_root: &Path, id: &str) -> Result<String, MapLoadError> {
    if !is_valid_mod_id(id) {
        return Err(MapLoadError::Forbidden);
    }
    let Ok(mods_root) = fs::canonicalize(repo_root.join("mods")) else {
        return Err(MapLoadError::NotFound);
    };
    let maps_root = mods_root.join("maps");
    let Ok(maps_root_canon) = fs::canonicalize(&maps_root) else {
        return Err(MapLoadError::NotFound);
    };
    if !maps_root_canon.starts_with(&mods_root) || !maps_root_canon.is_dir() {
        return Err(MapLoadError::Forbidden);
    }
    let mod_dir = maps_root_canon.join(id);
    let Ok(mod_dir_canon) = fs::canonicalize(&mod_dir) else {
        return Err(MapLoadError::NotFound);
    };
    if !mod_dir_canon.starts_with(&maps_root_canon) || !mod_dir_canon.is_dir() {
        return Err(MapLoadError::Forbidden);
    }

    let map_path = mod_dir_canon.join("map.json");
    let Ok(map_canon) = fs::canonicalize(&map_path) else {
        return Err(MapLoadError::NotFound);
    };
    if !map_canon.starts_with(&mod_dir_canon) || !map_canon.is_file() {
        return Err(MapLoadError::Forbidden);
    }
    let Ok(meta) = fs::metadata(&map_canon) else {
        return Err(MapLoadError::NotFound);
    };
    if meta.len() > MAX_MOD_JSON_BYTES {
        return Err(MapLoadError::Invalid("map.json exceeds size limit".to_string()));
    }
    let raw = fs::read_to_string(&map_canon).map_err(|_| MapLoadError::NotFound)?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| MapLoadError::Invalid(format!("invalid JSON: {e}")))?;
    validate_map_value(&val).map_err(MapLoadError::Invalid)?;
    Ok(raw)
}

/// Resolves an HTTP path `/mods/<kind>/<id>/<relpath>` to a verified regular file
/// strictly inside the canonicalized `<repo_root>/mods/<kind>/<id>/` directory.
///
/// Strictly rejects:
/// - `mods/bots/...` (403 Forbidden — bot code stays private to host)
/// - `_templates` or any underscore/dot-prefixed folder (403 Forbidden)
/// - Any path traversal (`..`, `.`, `\`, `\0`, `:`, symlinks escaping the mod folder)
pub fn resolve_mod_asset_path(
    repo_root: &Path,
    decoded_path: &str,
) -> Result<PathBuf, ModAssetError> {
    if has_unsafe_path_tokens(decoded_path) {
        return Err(ModAssetError::Forbidden);
    }
    let Some(rest) = decoded_path.strip_prefix("/mods/") else {
        return Err(ModAssetError::Forbidden);
    };
    let mut parts = rest.splitn(3, '/');
    let Some(kind) = parts.next() else {
        return Err(ModAssetError::Forbidden);
    };
    let Some(id) = parts.next() else {
        return Err(ModAssetError::Forbidden);
    };
    let Some(rel_path) = parts.next() else {
        return Err(ModAssetError::Forbidden);
    };

    // Never expose host bot code or internal/template directories over HTTP.
    if kind == "bots" || kind.starts_with('_') || kind.starts_with('.') {
        return Err(ModAssetError::Forbidden);
    }
    if !matches!(kind, "skins" | "sounds" | "vfx" | "maps") {
        return Err(ModAssetError::NotFound);
    }
    if !is_valid_mod_id(id) {
        return Err(ModAssetError::Forbidden);
    }
    if rel_path.is_empty() || has_unsafe_path_tokens(rel_path) {
        return Err(ModAssetError::Forbidden);
    }

    let mut rel_segments = Vec::new();
    for seg in rel_path.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.starts_with('.') {
            return Err(ModAssetError::Forbidden);
        }
        rel_segments.push(seg);
    }
    if rel_segments.is_empty() {
        return Err(ModAssetError::Forbidden);
    }

    let Ok(mods_root) = fs::canonicalize(repo_root.join("mods")) else {
        return Err(ModAssetError::NotFound);
    };
    let mod_dir = mods_root.join(kind).join(id);
    let Ok(mod_dir_canon) = fs::canonicalize(&mod_dir) else {
        return Err(ModAssetError::NotFound);
    };
    if !mod_dir_canon.starts_with(&mods_root) || !mod_dir_canon.is_dir() {
        return Err(ModAssetError::Forbidden);
    }

    let mut candidate = mod_dir_canon.clone();
    for seg in rel_segments {
        candidate.push(seg);
    }
    let Ok(resolved) = fs::canonicalize(&candidate) else {
        return Err(ModAssetError::NotFound);
    };
    if !resolved.starts_with(&mod_dir_canon) || !resolved.starts_with(&mods_root) {
        return Err(ModAssetError::Forbidden);
    }
    if !resolved.is_file() {
        return Err(ModAssetError::NotFound);
    }
    Ok(resolved)
}

/// Validates a custom map JSON object (`width`, `height`, `passages`, optional `spawns` & `no_crate_cells`).
pub fn validate_map_value(val: &Value) -> Result<(u32, u32), String> {
    let Some(obj) = val.as_object() else {
        return Err("map.json root must be a JSON object".to_string());
    };
    let width = obj
        .get("width")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| "missing or invalid integer 'width'".to_string())?;
    let height = obj
        .get("height")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| "missing or invalid integer 'height'".to_string())?;
    if !(MIN_MAP_DIM..=MAX_MAP_DIM).contains(&width) || !(MIN_MAP_DIM..=MAX_MAP_DIM).contains(&height) {
        return Err(format!(
            "map dimensions {width}x{height} out of supported range {MIN_MAP_DIM}..={MAX_MAP_DIM}"
        ));
    }

    let passages = obj
        .get("passages")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing 'passages' array".to_string())?;
    if passages.is_empty() {
        return Err("'passages' must contain at least one passage".to_string());
    }
    let max_passages = (width as usize) * (height as usize) * 4;
    if passages.len() > max_passages {
        return Err("too many passages".to_string());
    }
    for (idx, item) in passages.iter().enumerate() {
        let Some(arr) = item.as_array() else {
            return Err(format!("passage[{idx}] must be a 4-element array"));
        };
        if arr.len() != 4 {
            return Err(format!("passage[{idx}] must have exactly 4 coordinates"));
        }
        let coords: Option<[u32; 4]> = (0..4)
            .map(|i| arr[i].as_u64().and_then(|v| u32::try_from(v).ok()))
            .collect::<Option<Vec<u32>>>()
            .and_then(|v| v.try_into().ok());
        let Some([x1, y1, x2, y2]) = coords else {
            return Err(format!("passage[{idx}] coordinates must be non-negative integers"));
        };
        if x1 >= width || x2 >= width || y1 >= height || y2 >= height {
            return Err(format!(
                "passage[{idx}] ([{x1},{y1},{x2},{y2}]) is out of bounds for {width}x{height}"
            ));
        }
        if x1.abs_diff(x2) + y1.abs_diff(y2) != 1 {
            return Err(format!(
                "passage[{idx}] ([{x1},{y1}] -> [{x2},{y2}]) must connect orthogonally adjacent cells"
            ));
        }
    }

    for field in ["spawns", "no_crate_cells"] {
        if let Some(cell_val) = obj.get(field) {
            if cell_val.is_null() {
                continue;
            }
            let Some(cells) = cell_val.as_array() else {
                return Err(format!("'{field}' must be an array of [x, y] pairs"));
            };
            for (idx, cell) in cells.iter().enumerate() {
                let Some(pair) = cell.as_array() else {
                    return Err(format!("{field}[{idx}] must be an [x, y] pair"));
                };
                if pair.len() != 2 {
                    return Err(format!("{field}[{idx}] must have 2 elements"));
                }
                let x = pair[0].as_u64().and_then(|v| u32::try_from(v).ok());
                let y = pair[1].as_u64().and_then(|v| u32::try_from(v).ok());
                match (x, y) {
                    (Some(cx), Some(cy)) if cx < width && cy < height => {}
                    _ => {
                        return Err(format!(
                            "{field}[{idx}] out of bounds for {width}x{height}"
                        ));
                    }
                }
            }
        }
    }

    Ok((width, height))
}

fn scan_pack_kind(mods_root: &Path, kind: &str) -> Vec<ModPackEntry> {
    let kind_dir = mods_root.join(kind);
    let Ok(kind_canon) = fs::canonicalize(&kind_dir) else {
        return Vec::new();
    };
    if !kind_canon.starts_with(mods_root) || !kind_canon.is_dir() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (id, mod_dir) in list_valid_mod_subdirs(mods_root, &kind_canon) {
        if id.eq_ignore_ascii_case(BUILTIN_PACK_ID) {
            continue;
        }
        let Some(val) = read_mod_json(&mod_dir, "pack.json") else {
            continue;
        };
        let Some(obj) = val.as_object() else {
            continue;
        };
        let (name, author, version, description) = extract_common_meta(obj, &id);
        let base_url = format!("/mods/{kind}/{id}");
        out.push(ModPackEntry {
            id,
            name,
            author,
            version,
            description,
            builtin: false,
            base_url,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn scan_maps(mods_root: &Path) -> Vec<MapModEntry> {
    let kind_dir = mods_root.join("maps");
    let Ok(kind_canon) = fs::canonicalize(&kind_dir) else {
        return Vec::new();
    };
    if !kind_canon.starts_with(mods_root) || !kind_canon.is_dir() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (id, mod_dir) in list_valid_mod_subdirs(mods_root, &kind_canon) {
        let Some(val) = read_mod_json(&mod_dir, "map.json") else {
            continue;
        };
        let Ok((width, height)) = validate_map_value(&val) else {
            continue;
        };
        let Some(obj) = val.as_object() else {
            continue;
        };
        let (name, author, version, description) = extract_common_meta(obj, &id);
        let base_url = format!("/mods/maps/{id}");
        let url = format!("/api/mods/maps/{id}");
        out.push(MapModEntry {
            id,
            name,
            author,
            version,
            description,
            builtin: false,
            base_url,
            width,
            height,
            url,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn scan_vfx(mods_root: &Path) -> Vec<VfxModEntry> {
    let kind_dir = mods_root.join("vfx");
    let Ok(kind_canon) = fs::canonicalize(&kind_dir) else {
        return Vec::new();
    };
    if !kind_canon.starts_with(mods_root) || !kind_canon.is_dir() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (id, mod_dir) in list_valid_mod_subdirs(mods_root, &kind_canon) {
        if id.eq_ignore_ascii_case(BUILTIN_VFX_ID) {
            continue;
        }
        let Some(val) = read_mod_json(&mod_dir, "vfx.json") else {
            continue;
        };
        let Some(obj) = val.as_object() else {
            continue;
        };
        if !matches!(obj.get("overrides"), Some(Value::Object(_))) {
            continue;
        }
        let (name, author, version, description) = extract_common_meta(obj, &id);
        let base_url = format!("/mods/vfx/{id}");
        let url = format!("/mods/vfx/{id}/vfx.json");
        out.push(VfxModEntry {
            id,
            name,
            author,
            version,
            description,
            builtin: false,
            base_url,
            url,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn list_valid_mod_subdirs(mods_root: &Path, kind_canon: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(kind_canon) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_valid_mod_id(&name) {
            continue;
        }
        let Ok(canon) = fs::canonicalize(entry.path()) else {
            continue;
        };
        if !canon.starts_with(mods_root) || !canon.starts_with(kind_canon) || !canon.is_dir() {
            continue;
        }
        dirs.push((name, canon));
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    dirs
}

fn read_mod_json(mod_dir: &Path, file_name: &str) -> Option<Value> {
    let path = mod_dir.join(file_name);
    let canon = fs::canonicalize(&path).ok()?;
    if !canon.starts_with(mod_dir) || !canon.is_file() {
        return None;
    }
    let meta = fs::metadata(&canon).ok()?;
    if meta.len() > MAX_MOD_JSON_BYTES {
        return None;
    }
    let raw = fs::read_to_string(&canon).ok()?;
    serde_json::from_str::<Value>(&raw).ok()
}

fn extract_common_meta(
    obj: &serde_json::Map<String, Value>,
    fallback_id: &str,
) -> (String, String, String, String) {
    let name = json_nonempty_str(obj, "name")
        .unwrap_or(fallback_id)
        .to_string();
    let author = json_nonempty_str(obj, "author")
        .unwrap_or("Community")
        .to_string();
    let version = json_nonempty_str(obj, "version")
        .unwrap_or("1.0.0")
        .to_string();
    let description = json_nonempty_str(obj, "description")
        .or_else(|| json_nonempty_str(obj, "desc"))
        .unwrap_or("")
        .to_string();
    (name, author, version, description)
}

fn json_nonempty_str<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn has_unsafe_path_tokens(s: &str) -> bool {
    s.contains('\\')
        || s.contains('\0')
        || s.contains(':')
        || s.split('/').any(|seg| seg == ".." || seg == ".")
}

/// Resolves relative script/file arguments in a community bot's `command` array against `mod_dir`.
/// Rejects any argument attempting `..` traversal outside `mod_dir`.
fn resolve_bot_command(mod_dir: &Path, raw_args: &[String]) -> Option<(Vec<String>, bool)> {
    let mut resolved = Vec::with_capacity(raw_args.len());
    let mut available = true;

    for (idx, arg) in raw_args.iter().enumerate() {
        // Reject parent-directory traversal attempts inside any bot command argument.
        if arg
            .split(['/', '\\'])
            .any(|seg| seg == "..")
        {
            return None;
        }

        if idx == 0 {
            let p = Path::new(arg);
            if arg.contains('/') || arg.contains('\\') || arg.starts_with('.') {
                if p.is_absolute() {
                    return None;
                }
                let candidate = mod_dir.join(p);
                match fs::canonicalize(&candidate) {
                    Ok(canon) if canon.starts_with(mod_dir) && canon.is_file() => {
                        resolved.push(bots::clean_path_for_command(&canon));
                    }
                    Ok(_) => return None,
                    Err(_) => {
                        available = false;
                        resolved.push(bots::clean_path_for_command(&candidate));
                    }
                }
            } else {
                // PATH-resolved interpreter such as "python", "python3", "node"
                resolved.push(arg.clone());
            }
            continue;
        }

        // Subsequent arguments: keep CLI flags as-is; resolve relative script/file paths against `mod_dir`.
        if arg.starts_with('-') {
            resolved.push(arg.clone());
            continue;
        }

        let p = Path::new(arg);
        if p.is_relative() {
            let candidate = mod_dir.join(p);
            if candidate.exists() {
                match fs::canonicalize(&candidate) {
                    Ok(canon) if canon.starts_with(mod_dir) => {
                        resolved.push(bots::clean_path_for_command(&canon));
                    }
                    _ => return None,
                }
            } else if looks_like_script_or_relpath(arg) {
                available = false;
                resolved.push(bots::clean_path_for_command(&candidate));
            } else {
                resolved.push(arg.clone());
            }
        } else {
            resolved.push(arg.clone());
        }
    }

    Some((resolved, available))
}

fn looks_like_script_or_relpath(arg: &str) -> bool {
    if arg.contains('/') || arg.contains('\\') {
        return true;
    }
    let lower = arg.to_ascii_lowercase();
    [".py", ".js", ".mjs", ".cjs", ".ts", ".lua", ".rb", ".sh", ".bat", ".cmd", ".exe"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "tank_server_mods_test_{tag}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn valid_mod_id_rules() {
        assert!(is_valid_mod_id("crossroads"));
        assert!(is_valid_mod_id("neon_arcade"));
        assert!(is_valid_mod_id("Skin-Pack_2"));
        assert!(!is_valid_mod_id(""));
        assert!(!is_valid_mod_id("_templates"));
        assert!(!is_valid_mod_id("_disabled"));
        assert!(!is_valid_mod_id(".hidden"));
        assert!(!is_valid_mod_id(".."));
        assert!(!is_valid_mod_id("a/b"));
        assert!(!is_valid_mod_id("a\\b"));
        assert!(!is_valid_mod_id("has space"));
        assert!(!is_valid_mod_id(&"a".repeat(MAX_MOD_ID_LEN + 1)));
    }

    #[test]
    fn missing_mods_dir_returns_builtin_defaults_gracefully() {
        let root = make_temp_root("missing");
        let catalog = scan_mods(&root);
        assert_eq!(catalog.skins.len(), 1);
        assert_eq!(catalog.skins[0].id, "4399_original");
        assert!(catalog.skins[0].builtin);
        assert_eq!(catalog.sounds.len(), 1);
        assert_eq!(catalog.sounds[0].id, "4399_original");
        assert!(catalog.sounds[0].builtin);
        assert_eq!(catalog.vfx.len(), 1);
        assert_eq!(catalog.vfx[0].id, "classic");
        assert!(catalog.vfx[0].builtin);
        assert!(catalog.maps.is_empty());
        assert_eq!(catalog.bots.len(), 5);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn discovers_repo_example_mods_and_skips_templates() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = scan_mods(&repo_root);

        assert!(
            catalog.maps.iter().any(|m| m.id == "crossroads" && m.width == 7 && m.height == 5),
            "expected crossroads 7x5 map in {:?}",
            catalog.maps
        );
        assert!(
            catalog.vfx.iter().any(|v| v.id == "neon_arcade" && !v.builtin),
            "expected neon_arcade VFX in {:?}",
            catalog.vfx
        );
        assert!(!catalog.skins.iter().any(|s| s.id.starts_with('_')));
        assert!(!catalog.sounds.iter().any(|s| s.id.starts_with('_')));
        assert!(!catalog.maps.iter().any(|m| m.id.starts_with('_')));
        assert!(!catalog.vfx.iter().any(|v| v.id.starts_with('_')));
        assert!(!catalog.bots.iter().any(|b| b.id.starts_with('_')));

        // Verify /api/mods output is valid JSON.
        let json_str = mods_catalog_json(&repo_root);
        let parsed: Value = serde_json::from_str(&json_str).expect("valid /api/mods JSON");
        assert!(parsed.get("skins").and_then(Value::as_array).is_some());
        assert!(parsed.get("sounds").and_then(Value::as_array).is_some());
        assert!(parsed.get("maps").and_then(Value::as_array).is_some());
        assert!(parsed.get("vfx").and_then(Value::as_array).is_some());
        assert!(parsed.get("bots").and_then(Value::as_array).is_some());
    }

    #[test]
    fn crossroads_map_is_valid_and_fully_connected() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let raw = load_validated_map_json(&repo_root, "crossroads").expect("load crossroads map");
        let val: Value = serde_json::from_str(&raw).expect("parse crossroads json");
        let (w, h) = validate_map_value(&val).expect("validate crossroads map");
        assert_eq!((w, h), (7, 5));

        // BFS check that all 35 cells are connected.
        let mut adj = vec![Vec::<usize>::new(); (w * h) as usize];
        for p in val["passages"].as_array().unwrap() {
            let x1 = p[0].as_u64().unwrap() as usize;
            let y1 = p[1].as_u64().unwrap() as usize;
            let x2 = p[2].as_u64().unwrap() as usize;
            let y2 = p[3].as_u64().unwrap() as usize;
            let a = y1 * w as usize + x1;
            let b = y2 * w as usize + x2;
            adj[a].push(b);
            adj[b].push(a);
        }
        let mut seen = vec![false; (w * h) as usize];
        let mut q = VecDeque::new();
        seen[0] = true;
        q.push_back(0usize);
        while let Some(u) = q.pop_front() {
            for &v in &adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    q.push_back(v);
                }
            }
        }
        assert!(
            seen.iter().all(|&v| v),
            "every cell in 7x5 crossroads arena must be reachable"
        );
    }

    #[test]
    fn asset_resolver_blocks_traversal_bots_and_templates() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

        assert_eq!(
            resolve_mod_asset_path(&repo_root, "/mods/skins/../../Cargo.toml"),
            Err(ModAssetError::Forbidden)
        );
        assert_eq!(
            resolve_mod_asset_path(&repo_root, "/mods/bots/my_bot/bot.py"),
            Err(ModAssetError::Forbidden)
        );
        assert_eq!(
            resolve_mod_asset_path(&repo_root, "/mods/_templates/skin_template/pack.json"),
            Err(ModAssetError::Forbidden)
        );
        assert_eq!(
            resolve_mod_asset_path(&repo_root, "/mods/skins/_templates/pack.json"),
            Err(ModAssetError::Forbidden)
        );
        assert_eq!(
            resolve_mod_asset_path(&repo_root, "/mods/vfx/neon_arcade/../crossroads/map.json"),
            Err(ModAssetError::Forbidden)
        );
        assert!(
            resolve_mod_asset_path(&repo_root, "/mods/vfx/neon_arcade/vfx.json").is_ok(),
            "valid neon_arcade vfx.json must resolve"
        );
    }

    #[test]
    fn community_bot_discovery_resolves_relative_script_path() {
        let root = make_temp_root("bot_discovery");
        let bot_dir = root.join("mods").join("bots").join("demo_bot");
        fs::create_dir_all(&bot_dir).unwrap();
        fs::write(bot_dir.join("bot.py"), "print('{}')\n").unwrap();
        fs::write(
            bot_dir.join("bot.json"),
            r#"{"id":"demo_bot","name":"DemoBot","author":"Tester","version":"1.2","description":"Hi","command":["python","bot.py","--fast"]}"#,
        )
        .unwrap();

        let bots = discover_community_bots(&root);
        assert_eq!(bots.len(), 1);
        assert_eq!(bots[0].id, "demo_bot");
        assert_eq!(bots[0].name, "DemoBot");
        assert!(bots[0].available);
        assert_eq!(bots[0].command[0], "python");
        assert!(
            bots[0].command[1].ends_with("bot.py") && Path::new(&bots[0].command[1]).is_absolute(),
            "script arg should resolve to absolute path: {:?}",
            bots[0].command
        );
        assert_eq!(bots[0].command[2], "--fast");

        // Traversal attempt in bot.json command must be rejected completely.
        let evil_dir = root.join("mods").join("bots").join("evil_bot");
        fs::create_dir_all(&evil_dir).unwrap();
        fs::write(
            evil_dir.join("bot.json"),
            r#"{"id":"evil_bot","name":"Evil","command":["python","../../escape.py"]}"#,
        )
        .unwrap();
        let bots_after = discover_community_bots(&root);
        assert_eq!(bots_after.len(), 1, "traversal bot must be rejected");

        let _ = fs::remove_dir_all(&root);
    }
}
