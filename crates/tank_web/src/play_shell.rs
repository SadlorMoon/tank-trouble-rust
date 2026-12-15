//! Pure-Rust `web-sys` playable game shell (`play.html` entry) for `tank_client::ClientApp`.
//!
//! Zero handwritten business JS:
//! - Parses URL options (`seed`, `brawl`, `large`, `mouse`, `preset`, `autostart`, `tab`, `room`,
//!   `name`, `ws` with full percent-decoding) in Rust.
//! - Adapts `<canvas>` backing pixels to `devicePixelRatio`, safe-area CSS insets, `visualViewport`,
//!   and `body.force-landscape` `90deg` soft-landscape rotation.
//! - Wires `WebAudioMixer` (iOS/mobile gesture unlock + visibility/focus resume + Mod sound packs),
//!   Mod skin pack hot-swap overlay on `4399_original`, binary `WebSocket`, transparent anchored
//!   `#tank-ime-input` Chinese IME & clipboard, multi-touch `PointerEvent` + haptics + fullscreen,
//!   `/api/preferences` + `localStorage` dual persistence, and `.ttrep` replay auto-upload /
//!   offline retry queue / `sendBeacon` unload flush / file picker / drag-drop / Blob download.

mod display;

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

use tank_client::audio::SoundCue;
use tank_client::painter::Viewport;
use tank_client::portraits::{
    encode_animated_portrait, PortraitKey, MAX_PORTRAIT_BYTES, MAX_PORTRAIT_FRAMES, PORTRAIT_FRAME_MS, PORTRAIT_H,
    PORTRAIT_SEATS, PORTRAIT_W,
};
use tank_client::ui::{ClientApp, HostCommand, ImeFocusSpec, MenuTab, PointerCursor};
use tank_client::assets::{Skin, SkinBuilder};
use tank_client::{default_4399_skin_paths, DuelPreset, MouseMode, RawAssetPack, ShowcaseEffect};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    AddEventListenerOptions, BinaryType, Blob, BlobPropertyBag, Clipboard, CloseEvent, Document,
    DragEvent, Element, Event, EventTarget, File, FileReader, HtmlAnchorElement,
    HtmlCanvasElement, HtmlElement, HtmlInputElement, HtmlTextAreaElement, KeyboardEvent,
    MessageEvent, MouseEvent, Performance, PointerEvent, RequestInit, Response, Url, WebSocket,
    Window,
};

const DESKTOP_MAX_DPR: f32 = 3.0;
const MOBILE_HIGH_DENSITY_MAX_DPR: f32 = 2.25;
const DEFAULT_SKIN_PACK_ID: &str = "4399_original";
const PRIMARY_SKIN_BASE: &str = "/assets/skins";
const FALLBACK_SKIN_BASE: &str = "/assets/skins/4399_original";
const IME_INPUT_ID: &str = "tank-ime-input";
const REPLAY_FILE_INPUT_ID: &str = "tank-replay-file";
const STORAGE_PREFS_KEY: &str = "tank_play_preferences_v1";
const STORAGE_REPLAY_OUTBOX_V2_KEY: &str = "tank_replay_outbox_v2";
const LEGACY_PENDING_REPLAYS_V1_KEY: &str = "tank_pending_replays_v1";
const LEGACY_TT4399_PENDING_REPLAYS_KEY: &str = "tt4399_pending_replays";
const STORAGE_LOCAL_REPLAYS_V1_KEY: &str = "tank_local_replays_v1";
const STORAGE_LARGE_REPLAY_V1_KEY: &str = "tank_replay_compact_v1";
const SESSION_RECONNECT_V1_KEY: &str = "tank_reconnect_session_v1";
const LOCAL_REPLAY_URL_PREFIX: &str = "local-replay://";
const MAX_REPLAY_OUTBOX_ENTRIES: usize = 8;
const MAX_MEMORY_LOCAL_REPLAYS: usize = 12;
const MAX_PERSISTED_LOCAL_REPLAYS: usize = 8;
const MAX_REPLAY_STORAGE_ITEM_BYTES: usize = 4 * 1024 * 1024;
const QUOTA_TOAST_MSG: &str = "浏览器存储空间不足或不可用，回放已保留在本页，请在关闭前打开并导出 .ttrep";
const MAX_SIDE_EFFECT_ROUNDS: usize = 4;

thread_local! {
    static ACTIVE_PLAY_SHELL: RefCell<Weak<RefCell<PlayShellState>>> = const { RefCell::new(Weak::new()) };
}

#[derive(Clone, Debug)]
struct PlayBootConfig {
    vfx: bool,
    bench: bool,
    seed: u64,
    brawl: bool,
    mode: Option<tank_client::MatchMode>,
    item_different:bool,
    large_maze: bool,
    mouse_mode: Option<MouseMode>,
    preset: Option<DuelPreset>,
    autostart: bool,
    explicit_tab: Option<MenuTab>,
    tab_online: bool,
    ws_url: Option<String>,
    room_id: Option<String>,
    player_name: Option<String>,
}

impl PlayBootConfig {
    fn from_search(search: &str, default_seed: u64) -> Self {
        let fallback_seed = if default_seed == 0 {
            0x4399_2026_1210_0001
        } else {
            default_seed
        };
        let mut cfg = Self {
            vfx: false,
            bench: false,
            seed: fallback_seed,
            brawl: false,
            mode:None,
            item_different:false,
            large_maze: false,
            mouse_mode: None,
            preset: None,
            autostart: false,
            explicit_tab: None,
            tab_online: false,
            ws_url: None,
            room_id: None,
            player_name: None,
        };

        let query = search.trim().strip_prefix('?').unwrap_or(search.trim());
        if query.is_empty() {
            return cfg;
        }

        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_k, raw_v) = match pair.split_once('=') {
                Some((k, v)) => (k.trim(), v.trim()),
                None => (pair.trim(), "1"),
            };
            let key = percent_decode_query(raw_k);
            let val = percent_decode_query(raw_v);
            let v_trim = val.trim();

            if key.eq_ignore_ascii_case("vfx") {
                if v_trim == "0"
                    || v_trim.eq_ignore_ascii_case("false")
                    || v_trim.eq_ignore_ascii_case("no")
                    || v_trim.eq_ignore_ascii_case("off")
                {
                    cfg.vfx = false;
                } else {
                    cfg.vfx =
                        parse_bool_param(v_trim) || ShowcaseEffect::from_query_param(v_trim).is_some();
                }
            } else if key.eq_ignore_ascii_case("bench") {
                cfg.bench = parse_bool_param(v_trim);
            } else if key.eq_ignore_ascii_case("seed") {
                if let Some(parsed) = parse_u64_param(v_trim) {
                    cfg.seed = if parsed == 0 { 1 } else { parsed };
                }
            } else if key.eq_ignore_ascii_case("mode") {
                cfg.mode=match v_trim {
                    "classic"=>Some(tank_client::MatchMode::Classic),"brawl"=>Some(tank_client::MatchMode::Brawl),
                    "item"=>Some(tank_client::MatchMode::ItemSame),_=>None,
                };
            } else if key.eq_ignore_ascii_case("item-mode") || key.eq_ignore_ascii_case("item_mode") {
                cfg.item_different=v_trim=="different";
            } else if key.eq_ignore_ascii_case("brawl") {
                cfg.brawl = parse_bool_param(v_trim);
            } else if key.eq_ignore_ascii_case("large") {
                cfg.large_maze = parse_bool_param(v_trim);
            } else if key.eq_ignore_ascii_case("mouse") {
                if v_trim.eq_ignore_ascii_case("classic") || v_trim == "1" {
                    cfg.mouse_mode = Some(MouseMode::Classic);
                } else if v_trim.eq_ignore_ascii_case("new") || v_trim == "2" {
                    cfg.mouse_mode = Some(MouseMode::New);
                } else if v_trim.eq_ignore_ascii_case("off") || v_trim == "0" {
                    cfg.mouse_mode = Some(MouseMode::Off);
                }
            } else if key.eq_ignore_ascii_case("preset") {
                if v_trim.eq_ignore_ascii_case("2p") || v_trim.eq_ignore_ascii_case("local2") {
                    cfg.preset = Some(DuelPreset::LocalTwo);
                } else if v_trim.eq_ignore_ascii_case("3p") || v_trim.eq_ignore_ascii_case("local3")
                {
                    cfg.preset = Some(DuelPreset::LocalThree);
                } else if v_trim.eq_ignore_ascii_case("watch")
                    || v_trim.eq_ignore_ascii_case("laika_watch")
                {
                    cfg.preset = Some(DuelPreset::LaikaWatch);
                } else if v_trim.eq_ignore_ascii_case("laika") || v_trim.eq_ignore_ascii_case("1p")
                {
                    cfg.preset = Some(DuelPreset::VsLaika);
                }
            } else if key.eq_ignore_ascii_case("autostart") {
                cfg.autostart = parse_bool_param(v_trim);
            } else if key.eq_ignore_ascii_case("tab") {
                if v_trim.eq_ignore_ascii_case("online") {
                    cfg.tab_online = true;
                    cfg.explicit_tab = Some(MenuTab::Online);
                } else if v_trim.eq_ignore_ascii_case("multi") {
                    cfg.explicit_tab = Some(MenuTab::Multi);
                } else if v_trim.eq_ignore_ascii_case("home") {
                    cfg.explicit_tab = Some(MenuTab::Home);
                } else if v_trim.eq_ignore_ascii_case("duel") {
                    cfg.explicit_tab = Some(MenuTab::Duel);
                } else if v_trim.eq_ignore_ascii_case("settings") {
                    cfg.explicit_tab = Some(MenuTab::Settings);
                } else if v_trim.eq_ignore_ascii_case("replay") {
                    cfg.explicit_tab = Some(MenuTab::Replay);
                }
            } else if key.eq_ignore_ascii_case("room") {
                if !v_trim.is_empty() {
                    cfg.room_id = Some(v_trim.to_string());
                }
            } else if key.eq_ignore_ascii_case("name") {
                if !v_trim.is_empty() {
                    cfg.player_name = Some(v_trim.to_string());
                }
            } else if key.eq_ignore_ascii_case("ws") && !v_trim.is_empty() {
                cfg.ws_url = Some(v_trim.to_string());
            }
        }

        if cfg.explicit_tab.is_none() && (cfg.room_id.is_some() || cfg.ws_url.is_some()) {
            cfg.tab_online = true;
            cfg.explicit_tab = Some(MenuTab::Online);
        }

        cfg
    }

    fn has_online_params(&self) -> bool {
        self.tab_online
            || self.ws_url.is_some()
            || self.room_id.is_some()
            || self.player_name.is_some()
    }

    fn apply_to_app(&self, app: &mut ClientApp, allow_match_start: bool) {
        if let Some(preset) = self.preset {
            app.select_duel_preset(preset);
        }
        if let Some(mode)=self.mode {
            app.set_pending_mode(if mode==tank_client::MatchMode::ItemSame && self.item_different {
                tank_client::MatchMode::ItemDifferent
            }else{mode});
        }else if self.brawl {
            app.set_pending_brawl(true);
        }
        if self.large_maze {
            app.set_pending_large_maze(true);
        }
        if self.has_online_params() {
            app.apply_url_online_params(
                self.tab_online,
                self.ws_url.as_deref(),
                self.room_id.as_deref(),
                self.player_name.as_deref(),
            );
        }
        if let Some(tab) = self.explicit_tab {
            app.set_active_tab(tab);
            if !self.autostart {
                app.set_menu_open(true);
            }
        }
        if allow_match_start && self.autostart {
            app.start_selected_duel();
        }
        if let Some(mode) = self.mouse_mode {
            app.session_mut().mouse_mut().set_mode(mode);
        }
    }
}

#[inline]
fn mouse_mode_name(mode: MouseMode) -> &'static str {
    match mode {
        MouseMode::Off => "off",
        MouseMode::Classic => "classic",
        MouseMode::New => "new",
    }
}

#[inline]
fn menu_tab_name(tab: MenuTab) -> &'static str {
    match tab {
        MenuTab::Home => "home",
        MenuTab::Duel => "duel",
        MenuTab::Multi => "multi",
        MenuTab::Online => "online",
        MenuTab::Settings => "settings",
        MenuTab::Replay => "replay",
    }
}

fn online_state_label<T: std::fmt::Debug>(state: &T) -> &'static str {
    let lower = format!("{state:?}").to_ascii_lowercase();
    if lower.contains("disconnect") || lower.contains("idle") || lower.contains("closed") {
        "disconnected"
    } else if lower.contains("match") || lower.contains("play") {
        "match"
    } else if lower.contains("lobby") || lower.contains("room") {
        "lobby"
    } else if lower.contains("connect") {
        "connecting"
    } else {
        "disconnected"
    }
}

fn escape_json_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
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

fn percent_decode_query(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[inline]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_hex_bytes(hex: &str) -> Option<Vec<u8>> {
    let clean = hex.trim().as_bytes();
    if clean.is_empty() || !clean.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    let mut i = 0;
    while i < clean.len() {
        let hi = hex_nibble(clean[i])?;
        let lo = hex_nibble(clean[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Some(out)
}

fn deserialize_pending_replays(blob: &str) -> Vec<(String, Vec<u8>)> {
    let mut items = Vec::new();
    for line in blob.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((enc_tag, hex_body)) = trimmed.split_once('\t') else {
            continue;
        };
        if let Some(bytes) = decode_hex_bytes(hex_body) {
            if !bytes.is_empty() && bytes.len() <= MAX_REPLAY_STORAGE_ITEM_BYTES {
                items.push((percent_decode_query(enc_tag), bytes));
            }
        }
    }
    // Don't drop a legacy record before its new copy is durable.
    items
}

pub(crate) fn is_loopback_hostname(hostname: &str) -> bool {
    let h = hostname.trim();
    h.eq_ignore_ascii_case("127.0.0.1")
        || h.eq_ignore_ascii_case("localhost")
        || h == "[::1]"
        || h == "::1"
}

pub(crate) fn fnv1a64_hex(bytes: &[u8]) -> String {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

#[inline]
fn is_valid_digest_hex(s: &str) -> bool {
    s.len() == 16
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit())
}

const B64_ENCODE_TABLE: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[inline]
fn b64_sextet(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut chunks = bytes.chunks_exact(3);
    for c in &mut chunks {
        let n = (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]);
        out.push(B64_ENCODE_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(B64_ENCODE_TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(B64_ENCODE_TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(B64_ENCODE_TABLE[(n & 0x3f) as usize] as char);
    }
    let rem = chunks.remainder();
    if rem.len() == 1 {
        let n = u32::from(rem[0]) << 16;
        out.push(B64_ENCODE_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(B64_ENCODE_TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem.len() == 2 {
        let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
        out.push(B64_ENCODE_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(B64_ENCODE_TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(B64_ENCODE_TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push('=');
    }
    out
}

pub(crate) fn decode_base64(raw: &str) -> Option<Vec<u8>> {
    let mut clean = Vec::with_capacity(raw.len());
    let mut pad_count = 0usize;
    for &b in raw.as_bytes() {
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            continue;
        }
        if b == b'=' {
            pad_count += 1;
            if pad_count > 2 {
                return None;
            }
        } else {
            if pad_count > 0 {
                return None;
            }
            clean.push(b64_sextet(b)?);
        }
    }
    if clean.is_empty() {
        return if pad_count == 0 {
            Some(Vec::new())
        } else {
            None
        };
    }
    if clean.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut chunks = clean.chunks_exact(4);
    for s in &mut chunks {
        let n = (u32::from(s[0]) << 18)
            | (u32::from(s[1]) << 12)
            | (u32::from(s[2]) << 6)
            | u32::from(s[3]);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
        out.push((n & 0xff) as u8);
    }
    let rem = chunks.remainder();
    if rem.len() == 2 {
        out.push((rem[0] << 2) | (rem[1] >> 4));
    } else if rem.len() == 3 {
        out.push((rem[0] << 2) | (rem[1] >> 4));
        out.push(((rem[1] & 0x0f) << 4) | (rem[2] >> 2));
    }
    Some(out)
}

struct MiniJsonCur<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> MiniJsonCur<'a> {
    #[inline]
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    #[inline]
    fn skip_ws(&mut self) {
        let bytes = self.src.as_bytes();
        while self.pos < bytes.len()
            && matches!(bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    #[inline]
    fn peek(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    #[inline]
    fn consume_byte(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    #[inline]
    fn next_char(&mut self) -> Option<char> {
        let ch = self.src.get(self.pos..)?.chars().next()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn read_hex4(&mut self) -> Option<u16> {
        let bytes = self.src.as_bytes();
        if self.pos + 4 > bytes.len() {
            return None;
        }
        let mut val = 0u16;
        for i in 0..4 {
            let nib = u16::from(hex_nibble(bytes[self.pos + i])?);
            val = (val << 4) | nib;
        }
        self.pos += 4;
        Some(val)
    }

    fn parse_string(&mut self) -> Option<String> {
        self.skip_ws();
        if !self.consume_byte(b'"') {
            return None;
        }
        let mut out = String::new();
        while let Some(ch) = self.next_char() {
            match ch {
                '"' => return Some(out),
                '\\' => {
                    let esc = self.next_char()?;
                    match esc {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let hi = self.read_hex4()?;
                            if (0xD800..=0xDBFF).contains(&hi) {
                                if self.src.get(self.pos..)?.starts_with("\\u") {
                                    self.pos += 2;
                                    let lo = self.read_hex4()?;
                                    if (0xDC00..=0xDFFF).contains(&lo) {
                                        let cp = 0x1_0000
                                            + (((u32::from(hi) - 0xD800) << 10)
                                                | (u32::from(lo) - 0xDC00));
                                        out.push(
                                            char::from_u32(cp)
                                                .unwrap_or(char::REPLACEMENT_CHARACTER),
                                        );
                                    } else {
                                        out.push(char::REPLACEMENT_CHARACTER);
                                    }
                                } else {
                                    out.push(char::REPLACEMENT_CHARACTER);
                                }
                            } else {
                                out.push(
                                    char::from_u32(u32::from(hi))
                                        .unwrap_or(char::REPLACEMENT_CHARACTER),
                                );
                            }
                        }
                        _ => return None,
                    }
                }
                c if (c as u32) < 0x20 => return None,
                c => out.push(c),
            }
        }
        None
    }

    fn parse_token(&mut self) -> Option<u128> {
        self.skip_ws();
        if self.peek() == Some(b'"') {
            let s = self.parse_string()?;
            return s.trim().parse::<u128>().ok();
        }
        let start = self.pos;
        let bytes = self.src.as_bytes();
        while self.pos < bytes.len() && bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == start {
            None
        } else {
            self.src.get(start..self.pos)?.parse::<u128>().ok()
        }
    }

    fn skip_value(&mut self, depth: usize) -> Option<()> {
        if depth > 32 {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'"' => {
                let _ = self.parse_string()?;
                Some(())
            }
            b'{' => {
                self.pos += 1;
                self.skip_ws();
                if self.consume_byte(b'}') {
                    return Some(());
                }
                loop {
                    let _ = self.parse_string()?;
                    self.skip_ws();
                    if !self.consume_byte(b':') {
                        return None;
                    }
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    if self.consume_byte(b',') {
                        continue;
                    }
                    if self.consume_byte(b'}') {
                        return Some(());
                    }
                    return None;
                }
            }
            b'[' => {
                self.pos += 1;
                self.skip_ws();
                if self.consume_byte(b']') {
                    return Some(());
                }
                loop {
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    if self.consume_byte(b',') {
                        continue;
                    }
                    if self.consume_byte(b']') {
                        return Some(());
                    }
                    return None;
                }
            }
            b't' => {
                if self.src.get(self.pos..)?.starts_with("true") {
                    self.pos += 4;
                    Some(())
                } else {
                    None
                }
            }
            b'f' => {
                if self.src.get(self.pos..)?.starts_with("false") {
                    self.pos += 5;
                    Some(())
                } else {
                    None
                }
            }
            b'n' => {
                if self.src.get(self.pos..)?.starts_with("null") {
                    self.pos += 4;
                    Some(())
                } else {
                    None
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = self.pos;
                let bytes = self.src.as_bytes();
                let mut has_digit = false;
                while self.pos < bytes.len()
                    && matches!(
                        bytes[self.pos],
                        b'0'..=b'9' | b'.' | b'+' | b'-' | b'e' | b'E'
                    )
                {
                    if bytes[self.pos].is_ascii_digit() {
                        has_digit = true;
                    }
                    self.pos += 1;
                }
                if self.pos > start && has_digit {
                    Some(())
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn read_array_inner_slice(&mut self) -> Option<&'a str> {
        self.skip_ws();
        if !self.consume_byte(b'[') {
            return None;
        }
        let inner_start = self.pos;
        self.skip_ws();
        if self.consume_byte(b']') {
            return Some("");
        }
        loop {
            self.skip_value(1)?;
            self.skip_ws();
            if self.consume_byte(b',') {
                continue;
            }
            let inner_end = self.pos;
            if self.consume_byte(b']') {
                return Some(self.src.get(inner_start..inner_end)?.trim());
            }
            return None;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReplayOutboxEntry {
    pub digest: String,
    pub tag: String,
    pub bytes: Vec<u8>,
}

pub(crate) type BrowserLocalReplay = ReplayOutboxEntry;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReconnectSessionRecord {
    pub ws_url: String,
    pub room_id: String,
    pub player_name: String,
    pub role: String,
    pub token: u128,
}

pub(crate) fn serialize_replay_outbox_json(entries: &[ReplayOutboxEntry]) -> String {
    let mut out = String::from("[");
    let mut emitted = 0usize;
    for entry in entries {
        if entry.bytes.is_empty() || entry.bytes.len() > MAX_REPLAY_STORAGE_ITEM_BYTES {
            continue;
        }
        if emitted > 0 {
            out.push(',');
        }
        emitted += 1;
        let digest = if is_valid_digest_hex(&entry.digest) {
            entry.digest.to_ascii_lowercase()
        } else {
            fnv1a64_hex(&entry.bytes)
        };
        let b64 = encode_base64(&entry.bytes);
        out.push_str("{\"digest\":");
        out.push_str(&escape_json_string(&digest));
        out.push_str(",\"tag\":");
        out.push_str(&escape_json_string(&entry.tag));
        out.push_str(",\"b64\":");
        out.push_str(&escape_json_string(&b64));
        out.push('}');
    }
    out.push(']');
    out
}

pub(crate) fn parse_replay_outbox_json(json: &str) -> Vec<ReplayOutboxEntry> {
    let mut cur = MiniJsonCur::new(json);
    cur.skip_ws();
    if !cur.consume_byte(b'[') {
        return Vec::new();
    }
    let mut out: Vec<ReplayOutboxEntry> = Vec::new();
    cur.skip_ws();
    if cur.consume_byte(b']') {
        return out;
    }
    loop {
        cur.skip_ws();
        if !cur.consume_byte(b'{') {
            break;
        }
        let mut tag = String::new();
        let mut b64_opt: Option<String> = None;
        cur.skip_ws();
        let mut ok_obj = true;
        if !cur.consume_byte(b'}') {
            loop {
                let Some(k) = cur.parse_string() else {
                    ok_obj = false;
                    break;
                };
                cur.skip_ws();
                if !cur.consume_byte(b':') {
                    ok_obj = false;
                    break;
                }
                match k.as_str() {
                    "tag" => match cur.parse_string() {
                        Some(v) => tag = v,
                        None => {
                            ok_obj = false;
                            break;
                        }
                    },
                    "b64" => match cur.parse_string() {
                        Some(v) => b64_opt = Some(v),
                        None => {
                            ok_obj = false;
                            break;
                        }
                    },
                    _ => {
                        if cur.skip_value(1).is_none() {
                            ok_obj = false;
                            break;
                        }
                    }
                }
                cur.skip_ws();
                if cur.consume_byte(b',') {
                    continue;
                }
                if cur.consume_byte(b'}') {
                    break;
                }
                ok_obj = false;
                break;
            }
        }
        if !ok_obj {
            break;
        }
        if let Some(b64) = b64_opt {
            if let Some(bytes) = decode_base64(&b64) {
                if !bytes.is_empty() && bytes.len() <= MAX_REPLAY_STORAGE_ITEM_BYTES {
                    let digest = fnv1a64_hex(&bytes);
                    if !out.iter().any(|e| e.digest == digest) {
                        out.push(ReplayOutboxEntry { digest, tag, bytes });
                    }
                }
            }
        }
        cur.skip_ws();
        if cur.consume_byte(b',') {
            continue;
        }
        if cur.consume_byte(b']') {
            break;
        }
        break;
    }
    out
}

pub(crate) fn serialize_local_replay_ring_json(entries: &[BrowserLocalReplay]) -> String {
    let mut out = String::from("[");
    let mut emitted = 0usize;
    for entry in entries {
        if entry.bytes.is_empty() || entry.bytes.len() > MAX_REPLAY_STORAGE_ITEM_BYTES {
            continue;
        }
        if emitted > 0 {
            out.push(',');
        }
        emitted += 1;
        let digest = if is_valid_digest_hex(&entry.digest) {
            entry.digest.to_ascii_lowercase()
        } else {
            fnv1a64_hex(&entry.bytes)
        };
        let b64 = encode_base64(&entry.bytes);
        out.push_str("{\"digest\":");
        out.push_str(&escape_json_string(&digest));
        out.push_str(",\"tag\":");
        out.push_str(&escape_json_string(&entry.tag));
        out.push_str(",\"size\":");
        out.push_str(&entry.bytes.len().to_string());
        out.push_str(",\"b64\":");
        out.push_str(&escape_json_string(&b64));
        out.push('}');
    }
    out.push(']');
    out
}

pub(crate) fn parse_local_replay_ring_json(json: &str) -> Vec<BrowserLocalReplay> {
    let mut cur = MiniJsonCur::new(json);
    cur.skip_ws();
    if !cur.consume_byte(b'[') {
        return Vec::new();
    }
    let mut out: Vec<BrowserLocalReplay> = Vec::new();
    cur.skip_ws();
    if cur.consume_byte(b']') {
        return out;
    }
    loop {
        cur.skip_ws();
        if !cur.consume_byte(b'{') {
            break;
        }
        let mut tag = String::new();
        let mut b64_opt: Option<String> = None;
        cur.skip_ws();
        let mut ok_obj = true;
        if !cur.consume_byte(b'}') {
            loop {
                let Some(k) = cur.parse_string() else {
                    ok_obj = false;
                    break;
                };
                cur.skip_ws();
                if !cur.consume_byte(b':') {
                    ok_obj = false;
                    break;
                }
                match k.as_str() {
                    "tag" => match cur.parse_string() {
                        Some(v) => tag = v,
                        None => {
                            ok_obj = false;
                            break;
                        }
                    },
                    "b64" => match cur.parse_string() {
                        Some(v) => b64_opt = Some(v),
                        None => {
                            ok_obj = false;
                            break;
                        }
                    },
                    _ => {
                        if cur.skip_value(1).is_none() {
                            ok_obj = false;
                            break;
                        }
                    }
                }
                cur.skip_ws();
                if cur.consume_byte(b',') {
                    continue;
                }
                if cur.consume_byte(b'}') {
                    break;
                }
                ok_obj = false;
                break;
            }
        }
        if !ok_obj {
            break;
        }
        if let Some(b64) = b64_opt {
            if let Some(bytes) = decode_base64(&b64) {
                if !bytes.is_empty() && bytes.len() <= MAX_REPLAY_STORAGE_ITEM_BYTES {
                    let digest = fnv1a64_hex(&bytes);
                    if !out.iter().any(|e| e.digest == digest) && out.len() < MAX_MEMORY_LOCAL_REPLAYS
                    {
                        out.push(BrowserLocalReplay { digest, tag, bytes });
                    }
                }
            }
        }
        cur.skip_ws();
        if cur.consume_byte(b',') {
            continue;
        }
        if cur.consume_byte(b']') {
            break;
        }
        break;
    }
    out
}

pub(crate) fn upsert_local_replay_ring(
    ring: &mut Vec<BrowserLocalReplay>,
    mut entry: BrowserLocalReplay,
) {
    if entry.bytes.is_empty() || entry.bytes.len() > MAX_REPLAY_STORAGE_ITEM_BYTES {
        return;
    }
    if !is_valid_digest_hex(&entry.digest) {
        entry.digest = fnv1a64_hex(&entry.bytes);
    } else {
        entry.digest.make_ascii_lowercase();
    }
    ring.retain(|existing| !existing.digest.eq_ignore_ascii_case(&entry.digest));
    ring.insert(0, entry);
    if ring.len() > MAX_MEMORY_LOCAL_REPLAYS {
        ring.truncate(MAX_MEMORY_LOCAL_REPLAYS);
    }
}

pub(crate) fn sanitize_replay_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    let stem = trimmed
        .strip_suffix(".ttrep")
        .or_else(|| trimmed.strip_suffix(".TTREP"))
        .unwrap_or(trimmed)
        .trim();
    let mut out = String::with_capacity(stem.len());
    let mut prev_underscore = false;
    let mut char_count = 0usize;
    for ch in stem.chars() {
        if char_count >= 32 {
            break;
        }
        if ch.is_alphanumeric() || ch == '-' {
            out.push(ch);
            prev_underscore = false;
            char_count += 1;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
            char_count += 1;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        String::from("local")
    } else {
        out
    }
}

fn extract_replays_inner_items_slice(server_json: &str) -> &str {
    let mut cur = MiniJsonCur::new(server_json);
    cur.skip_ws();
    if cur.peek() == Some(b'[') {
        return cur.read_array_inner_slice().unwrap_or("");
    }
    if !cur.consume_byte(b'{') {
        return "";
    }
    cur.skip_ws();
    if cur.consume_byte(b'}') {
        return "";
    }
    loop {
        let Some(key) = cur.parse_string() else {
            return "";
        };
        cur.skip_ws();
        if !cur.consume_byte(b':') {
            return "";
        }
        if matches!(key.as_str(), "replays" | "items" | "entries") {
            return cur.read_array_inner_slice().unwrap_or("");
        }
        if cur.skip_value(1).is_none() {
            return "";
        }
        cur.skip_ws();
        if cur.consume_byte(b',') {
            continue;
        }
        return "";
    }
}

pub(crate) fn build_merged_replay_catalog_json(
    local_ring: &[BrowserLocalReplay],
    server_replays_json: &str,
) -> String {
    let server_inner = extract_replays_inner_items_slice(server_replays_json);
    let mut out = String::with_capacity(local_ring.len() * 140 + server_inner.len() + 4);
    out.push('[');
    let mut emitted = 0usize;
    for item in local_ring {
        if emitted > 0 {
            out.push(',');
        }
        emitted += 1;
        let sanitized = sanitize_replay_tag(&item.tag);
        let digest = if is_valid_digest_hex(&item.digest) {
            item.digest.to_ascii_lowercase()
        } else {
            fnv1a64_hex(&item.bytes)
        };
        let digest8: String = digest.chars().take(8).collect();
        let file_label = format!("[本机浏览器] {sanitized}_{digest8}.ttrep");
        let url = format!("{LOCAL_REPLAY_URL_PREFIX}{digest}");
        out.push_str("{\"file\":");
        out.push_str(&escape_json_string(&file_label));
        out.push_str(",\"url\":");
        out.push_str(&escape_json_string(&url));
        out.push_str(",\"size_bytes\":");
        out.push_str(&item.bytes.len().to_string());
        out.push('}');
    }
    if !server_inner.is_empty() {
        if emitted > 0 {
            out.push(',');
        }
        out.push_str(server_inner);
    }
    out.push(']');
    out
}

pub(crate) fn normalize_ws_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    let (scheme_norm, rest) = if bytes.len() >= 5 && bytes[..5].eq_ignore_ascii_case(b"ws://") {
        ("ws://", &trimmed[5..])
    } else if bytes.len() >= 6 && bytes[..6].eq_ignore_ascii_case(b"wss://") {
        ("wss://", &trimmed[6..])
    } else {
        return trimmed.trim_end_matches('/').to_string();
    };
    let split_idx = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host_port = rest[..split_idx].trim().to_ascii_lowercase();
    if host_port.is_empty() {
        return String::new();
    }
    let tail = rest[split_idx..].trim_end_matches('/');
    format!("{scheme_norm}{host_port}{tail}")
}

#[inline]
pub(crate) fn normalize_room_id(raw: &str) -> String {
    raw.trim().to_string()
}

pub(crate) fn seat_role_tag<T: std::fmt::Debug>(role: &T) -> &'static str {
    let dbg = format!("{role:?}");
    if dbg.eq_ignore_ascii_case("Spectator") {
        "spectator"
    } else if dbg.eq_ignore_ascii_case("BotBridge") {
        "bot_bridge"
    } else if dbg.eq_ignore_ascii_case("ServerLaika") {
        "server_laika"
    } else {
        "human"
    }
}

pub(crate) fn encode_reconnect_session_json(rec: &ReconnectSessionRecord) -> String {
    let ws = normalize_ws_url(&rec.ws_url);
    let room = normalize_room_id(&rec.room_id);
    let name = rec.player_name.trim();
    let role = rec.role.trim().to_ascii_lowercase();
    format!(
        "{{\"ws_url\":{},\"room_id\":{},\"player_name\":{},\"role\":{},\"token\":\"{}\"}}",
        escape_json_string(&ws),
        escape_json_string(&room),
        escape_json_string(name),
        escape_json_string(&role),
        rec.token,
    )
}

pub(crate) fn decode_reconnect_session_json(json: &str) -> Option<ReconnectSessionRecord> {
    let mut cur = MiniJsonCur::new(json);
    cur.skip_ws();
    if !cur.consume_byte(b'{') {
        return None;
    }
    cur.skip_ws();
    if cur.consume_byte(b'}') {
        return None;
    }
    let mut ws_url = String::new();
    let mut room_id = String::new();
    let mut player_name = String::new();
    let mut role = String::new();
    let mut token_opt: Option<u128> = None;

    loop {
        let key = cur.parse_string()?;
        cur.skip_ws();
        if !cur.consume_byte(b':') {
            return None;
        }
        match key.as_str() {
            "ws_url" => ws_url = cur.parse_string()?,
            "room_id" => room_id = cur.parse_string()?,
            "player_name" => player_name = cur.parse_string()?,
            "role" => role = cur.parse_string()?,
            "token" => token_opt = cur.parse_token(),
            _ => cur.skip_value(1)?,
        }
        cur.skip_ws();
        if cur.consume_byte(b',') {
            continue;
        }
        if cur.consume_byte(b'}') {
            break;
        }
        return None;
    }

    let clean_ws = normalize_ws_url(&ws_url);
    let clean_room = normalize_room_id(&room_id);
    let clean_role = role.trim().to_ascii_lowercase();
    let token = token_opt?;
    if clean_ws.is_empty()
        || clean_room.is_empty()
        || token == 0
        || !matches!(clean_role.as_str(), "human" | "spectator")
    {
        return None;
    }
    Some(ReconnectSessionRecord {
        ws_url: clean_ws,
        room_id: clean_room,
        player_name: player_name.trim().to_string(),
        role: clean_role,
        token,
    })
}

pub(crate) fn map_physical_safe_area_to_logical(
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
    soft_landscape_cw90: bool,
) -> (f32, f32, f32, f32) {
    if soft_landscape_cw90 {
        // +90 deg CW rotation: (app_x, app_y) = (phys_y, W - phys_x)
        // app top (app_y=0 -> phys_x=W) = physical right
        // app right (app_x=H -> phys_y=H) = physical bottom
        // app bottom (app_y=W -> phys_x=0) = physical left
        // app left (app_x=0 -> phys_y=0, notch) = physical top
        (right, bottom, left, top)
    } else {
        (top, right, bottom, left)
    }
}

fn looks_like_nonempty_json_object(raw: &str) -> bool {
    let trimmed = raw.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return false;
    }
    let inner = trimmed[1..trimmed.len() - 1].trim();
    !inner.is_empty()
}

fn parse_css_px(raw: &str) -> f32 {
    let trimmed = raw.trim();
    let num_part = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
    num_part
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.0)
}

fn derive_default_ws_url(protocol: &str, host: &str) -> String {
    let scheme = if protocol.trim().eq_ignore_ascii_case("https:") {
        "wss"
    } else {
        "ws"
    };
    let clean_host = host.trim();
    if clean_host.is_empty() {
        String::from("ws://127.0.0.1:8080/ws")
    } else {
        format!("{scheme}://{clean_host}/ws")
    }
}

/// Maps physical client `(client_x, client_y)` into logical Canvas CSS coordinates `(lx, ly, inside)`,
/// inverting the `90deg` clockwise CSS rotation when `body.force-landscape` is active on a portrait screen.
#[inline]
#[allow(clippy::too_many_arguments)]
fn map_client_to_logical_canvas(
    client_x: f32,
    client_y: f32,
    raw_w: f32,
    raw_h: f32,
    rect_x: f32,
    rect_y: f32,
    rect_w: f32,
    rect_h: f32,
    soft_rotated: bool,
) -> (f32, f32, bool) {
    if soft_rotated {
        let lx = client_y;
        let ly = raw_w - client_x;
        let inside =
            raw_h > 0.0 && raw_w > 0.0 && lx >= 0.0 && ly >= 0.0 && lx <= raw_h && ly <= raw_w;
        (lx, ly, inside)
    } else {
        let lx = client_x - rect_x;
        let ly = client_y - rect_y;
        let inside = rect_w > 0.0
            && rect_h > 0.0
            && lx >= 0.0
            && ly >= 0.0
            && lx <= rect_w
            && ly <= rect_h;
        (lx, ly, inside)
    }
}

/// Maps logical `ImeFocusSpec` rectangle into physical fixed viewport `(left, top, width, height)`.
#[inline]
fn map_ime_rect_to_screen(
    spec: &ImeFocusSpec,
    raw_w: f32,
    soft_rotated: bool,
) -> (f32, f32, f32, f32) {
    if soft_rotated {
        let sx = (raw_w - spec.css_y - spec.css_h).max(0.0);
        let sy = spec.css_x.max(0.0);
        let sw = spec.css_h.max(24.0);
        let sh = spec.css_w.max(24.0);
        (sx, sy, sw, sh)
    } else {
        (
            spec.css_x.max(0.0),
            spec.css_y.max(0.0),
            spec.css_w.max(24.0),
            spec.css_h.max(24.0),
        )
    }
}

fn parse_u64_param(raw: &str) -> Option<u64> {
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        raw.parse::<u64>().ok()
    }
}

fn parse_bool_param(raw: &str) -> bool {
    matches!(
        raw.to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[inline]
fn splitmix64_nonzero(seed_bits: u64) -> u64 {
    let mut z = seed_bits.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let out = z ^ (z >> 31);
    if out == 0 {
        0x4399_2026_1210_0001
    } else {
        out
    }
}

#[inline]
fn select_max_dpr(css_w: f32, css_h: f32, raw_dpr: f32) -> f32 {
    if css_w.min(css_h) <= 900.0 && raw_dpr > 2.2 {
        MOBILE_HIGH_DENSITY_MAX_DPR
    } else {
        DESKTOP_MAX_DPR
    }
}

/// How long each frame may spend building the default skin.
const SKIN_BUILD_BUDGET_MS: f64 = 6.0;

struct PendingSkinBuild {
    builder: SkinBuilder,
    pack: RawAssetPack,
    files: u32,
}

/// A custom skin pack to load once the default one is in place.
type QueuedCustomSkin = (Window, String, String, RawAssetPack, u64);

struct PendingSkinLoader {
    pack: RawAssetPack,
    total: usize,
    completed: usize,
    loaded_count: usize,
    finished: bool,
    closures: Vec<Closure<dyn FnMut(JsValue)>>,
}

impl PendingSkinLoader {
    fn new(total: usize) -> Self {
        Self {
            pack: RawAssetPack::new(),
            total,
            completed: 0,
            loaded_count: 0,
            finished: false,
            closures: Vec::with_capacity(total.saturating_mul(4) + 4),
        }
    }
}

struct ActiveWebSocket {
    socket: WebSocket,
    _on_open: Closure<dyn FnMut(Event)>,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_error: Closure<dyn FnMut(Event)>,
    _on_close: Closure<dyn FnMut(CloseEvent)>,
}

impl ActiveWebSocket {
    fn detach_and_close(&self) {
        self.socket.set_onopen(None);
        self.socket.set_onmessage(None);
        self.socket.set_onerror(None);
        self.socket.set_onclose(None);
        let rs = self.socket.ready_state();
        if rs == WebSocket::CONNECTING || rs == WebSocket::OPEN {
            let _ = self.socket.close();
        }
    }
}

#[derive(Clone, Copy)]
enum CatalogKind {
    Bots,
    Mods,
    Replays,
}

struct PlayShellState {
    window: Window,
    document: Document,
    performance: Option<Performance>,
    canvas: HtmlCanvasElement,
    ime_input: Option<HtmlInputElement>,
    replay_file_input: Option<HtmlInputElement>,
    /// Hidden image picker for side-card portraits, made on first use.
    portrait_input: Option<HtmlInputElement>,
    portrait_pick_key: Option<PortraitKey>,
    painter: crate::WebCanvas2dPainter,
    mixer: Rc<RefCell<crate::WebAudioMixer>>,
    boot_cfg: PlayBootConfig,
    app: ClientApp,
    is_loopback_origin: bool,
    server_loopback_storage_denied: bool,
    local_prefs_mutated_since_boot: bool,
    local_replay_ring: Vec<BrowserLocalReplay>,
    latest_server_replays_json: String,
    in_flight_replay_digests: HashSet<String>,
    last_saved_reconnect_session: Option<ReconnectSessionRecord>,
    last_viewport: Viewport,
    last_render_ms: Option<f64>,
    raf_handle: Option<i32>,
    applied_cursor: &'static str,
    ema_dt_ms: f64,
    skin_loaded: bool,
    skin_files_loaded: u32,
    default_skin_pack: Option<RawAssetPack>,
    /// The built default skin, kept so switching back to it is instant.
    default_skin: Option<std::sync::Arc<Skin>>,
    /// The default skin being built a few milliseconds per frame (T20): building
    /// it in one go froze the page for over a second right after it opened.
    skin_build: Option<PendingSkinBuild>,
    active_skin_pack_id: String,
    skin_pack_generation: u64,
    pending_custom_skin: Option<(String, String)>,
    pending_skins: Option<Rc<RefCell<PendingSkinLoader>>>,
    active_ws: Option<ActiveWebSocket>,
    retired_sockets: Vec<ActiveWebSocket>,
    ws_generation: u64,
    ws_last_error_gen: Option<u64>,
    ime_active_field_id: Option<u8>,
    ime_composing: bool,
    ime_last_rect_bits: Option<(u32, u32, u32, u32, bool)>,
    force_landscape: bool,
    orientation: display::Orientation,
    ui_fallback_touch_id: Option<i32>,
    last_download_blob_url: Option<String>,
    in_flight_js_closures: HashMap<u64, Closure<dyn FnMut(JsValue)>>,
    retired_js_closures: Vec<Closure<dyn FnMut(JsValue)>>,
    in_flight_ev_closures: HashMap<u64, Closure<dyn FnMut(Event)>>,
    retired_ev_closures: Vec<Closure<dyn FnMut(Event)>>,
    next_cb_id: u64,
}

impl PlayShellState {
    #[inline]
    fn now_ms(&self) -> f64 {
        self.performance
            .as_ref()
            .map(Performance::now)
            .unwrap_or_else(js_sys::Date::now)
    }

    /// Works on the default skin for about [`SKIN_BUILD_BUDGET_MS`] and applies it once
    /// it is done. Returns a custom skin pack that was waiting for the default one.
    fn pump_skin_build(&mut self) -> Option<QueuedCustomSkin> {
        let perf = self.performance.clone();
        let now = || perf.as_ref().map(Performance::now).unwrap_or_else(js_sys::Date::now);
        let build = self.skin_build.as_mut()?;
        let start = now();
        while !build.builder.step() && now() - start < SKIN_BUILD_BUDGET_MS {}
        if !build.builder.is_done() {
            return None;
        }
        let build = self.skin_build.take()?;
        let skin = build.builder.finish().map(std::sync::Arc::new);
        self.default_skin_pack = Some(build.pack.clone());
        self.default_skin = skin.clone();
        self.painter.clear_sprites();
        self.painter.clear_cached_layers();
        self.app.set_skin(skin);
        self.skin_loaded = true;
        self.skin_files_loaded = build.files;
        let gen = self.skin_pack_generation;
        self.pending_custom_skin
            .take()
            .map(|(custom_id, custom_base)| (self.window.clone(), custom_id, custom_base, build.pack, gen))
    }

    fn gc_retired_closures(&mut self) {
        self.retired_js_closures.clear();
        self.retired_ev_closures.clear();
        self.retired_sockets.clear();
    }

    fn alloc_cb_id(&mut self) -> u64 {
        let id = self.next_cb_id;
        self.next_cb_id = self.next_cb_id.wrapping_add(1);
        id
    }

    fn retire_js_pair(&mut self, id_a: u64, id_b: u64) {
        if let Some(cb) = self.in_flight_js_closures.remove(&id_a) {
            self.retired_js_closures.push(cb);
        }
        if let Some(cb) = self.in_flight_js_closures.remove(&id_b) {
            self.retired_js_closures.push(cb);
        }
    }

    fn retire_ev_cb(&mut self, id: u64) {
        if let Some(cb) = self.in_flight_ev_closures.remove(&id) {
            self.retired_ev_closures.push(cb);
        }
    }

    fn raw_window_css_size(&self) -> (f32, f32) {
        let vv = self.window.visual_viewport();
        let win_w = self
            .window
            .inner_width()
            .ok()
            .and_then(|v| v.as_f64())
            .filter(|&w| w.is_finite() && w > 0.0);
        let win_h = self
            .window
            .inner_height()
            .ok()
            .and_then(|v| v.as_f64())
            .filter(|&h| h.is_finite() && h > 0.0);

        let raw_w = win_w
            .or_else(|| vv.as_ref().map(web_sys::VisualViewport::width).filter(|&w| w > 0.0))
            .unwrap_or_else(|| f64::from(self.canvas.client_width().max(1))) as f32;
        let raw_h = win_h
            .or_else(|| vv.as_ref().map(web_sys::VisualViewport::height).filter(|&h| h > 0.0))
            .unwrap_or_else(|| f64::from(self.canvas.client_height().max(1))) as f32;
        (raw_w.max(1.0), raw_h.max(1.0))
    }

    #[inline]
    fn is_soft_landscape_rotated(&self, raw_w: f32, raw_h: f32) -> bool {
        self.force_landscape && raw_w < raw_h
    }

    fn compute_current_viewport(&self) -> Viewport {
        let (raw_w, raw_h) = self.raw_window_css_size();
        let (css_w, css_h) = if self.is_soft_landscape_rotated(raw_w, raw_h) {
            (raw_h, raw_w)
        } else {
            (raw_w, raw_h)
        };
        let raw_dpr_f64 = self.window.device_pixel_ratio();
        let raw_dpr = if raw_dpr_f64.is_finite() && raw_dpr_f64 > 0.0 {
            raw_dpr_f64 as f32
        } else {
            1.0
        };
        let max_dpr = select_max_dpr(css_w, css_h, raw_dpr);
        Viewport::compute(css_w, css_h, raw_dpr, max_dpr)
    }

    fn refresh_safe_area_insets(&mut self) {
        let Some(doc_el) = self.document.document_element() else {
            return;
        };
        let Ok(Some(style)) = self.window.get_computed_style(&doc_el) else {
            return;
        };
        let top = style
            .get_property_value("--sat")
            .ok()
            .map(|s| parse_css_px(&s))
            .unwrap_or(0.0);
        let right = style
            .get_property_value("--sar")
            .ok()
            .map(|s| parse_css_px(&s))
            .unwrap_or(0.0);
        let bottom = style
            .get_property_value("--sab")
            .ok()
            .map(|s| parse_css_px(&s))
            .unwrap_or(0.0);
        let left = style
            .get_property_value("--sal")
            .ok()
            .map(|s| parse_css_px(&s))
            .unwrap_or(0.0);
        let (raw_w, raw_h) = self.raw_window_css_size();
        let (l_top, l_right, l_bottom, l_left) = map_physical_safe_area_to_logical(
            top,
            right,
            bottom,
            left,
            self.force_landscape && raw_h > raw_w,
        );
        self.app
            .set_safe_area_insets(l_top, l_right, l_bottom, l_left);
    }

    fn refresh_merged_replay_catalog(&mut self) {
        let combined = build_merged_replay_catalog_json(
            &self.local_replay_ring,
            &self.latest_server_replays_json,
        );
        self.app.set_replays_catalog_json(&combined);
    }

    fn map_client_point(&self, client_x: f32, client_y: f32) -> (f32, f32, bool) {
        let (raw_w, raw_h) = self.raw_window_css_size();
        let rotated = self.is_soft_landscape_rotated(raw_w, raw_h);
        let rect = self.canvas.get_bounding_client_rect();
        map_client_to_logical_canvas(
            client_x,
            client_y,
            raw_w,
            raw_h,
            rect.x() as f32,
            rect.y() as f32,
            rect.width() as f32,
            rect.height() as f32,
            rotated,
        )
    }

    fn sync_cursor(&mut self) {
        let cursor_css = match self.app.desired_cursor() {
            PointerCursor::Default => "default",
            PointerCursor::Pointer => "pointer",
            PointerCursor::Hidden => "none",
        };
        if self.applied_cursor != cursor_css {
            let _ = self.canvas.style().set_property("cursor", cursor_css);
            self.applied_cursor = cursor_css;
        }
    }

    fn teardown_active_ws(&mut self) {
        self.ws_generation = self.ws_generation.wrapping_add(1);
        if let Some(old) = self.active_ws.take() {
            old.detach_and_close();
            self.retired_sockets.push(old);
        }
    }

    fn handle_blur_or_hidden(&mut self) {
        self.app.on_blur_or_hidden();
        self.ui_fallback_touch_id = None;
        self.last_render_ms = None;
        if let Ok(mut m) = self.mixer.try_borrow_mut() {
            m.pause_for_background();
        }
        self.sync_cursor();
    }

    fn render_now(&mut self, now_ms: Option<f64>) {
        self.gc_retired_closures();
        if self
            .pending_skins
            .as_ref()
            .and_then(|rc| rc.try_borrow().ok().map(|l| l.finished))
            .unwrap_or(false)
        {
            self.pending_skins = None;
        }

        let vp = self.compute_current_viewport();
        self.painter
            .ensure_backing_size(vp.backing_width, vp.backing_height);
        self.last_viewport = vp;

        let dt_ms = match (now_ms, self.last_render_ms) {
            (Some(now), Some(prev)) => {
                let raw_dt = (now - prev).max(0.0);
                if raw_dt.is_finite() && raw_dt <= 1000.0 {
                    if raw_dt > 0.0 {
                        self.ema_dt_ms = if self.ema_dt_ms <= 0.0 {
                            raw_dt
                        } else {
                            self.ema_dt_ms * 0.90 + raw_dt * 0.10
                        };
                    }
                    Some(raw_dt)
                } else {
                    None
                }
            }
            _ => None,
        };

        if let Some(now) = now_ms {
            self.last_render_ms = Some(now);
        }

        let _counts = self.app.render_frame(&mut self.painter, vp, dt_ms);
        self.sync_cursor();
    }

    fn status_json(&self) -> String {
        let session = self.app.session();
        let snap = self.app.active_snapshot();
        let tanks = snap.tanks();
        let (maze_cols, maze_rows) = snap.dimensions();
        let alive_tanks = tanks.iter().filter(|t| t.alive).count();
        let mut scores_str = String::from("[");
        for (idx, tank) in tanks.iter().enumerate() {
            if idx > 0 {
                scores_str.push(',');
            }
            scores_str.push_str(&tank.score.to_string());
        }
        scores_str.push(']');

        let fps = if self.ema_dt_ms > 0.0 && self.ema_dt_ms.is_finite() {
            1000.0 / self.ema_dt_ms
        } else {
            0.0
        };
        let fps = if fps.is_finite() { fps } else { 0.0 };
        let cursor = if self.applied_cursor.is_empty() {
            "default"
        } else {
            self.applied_cursor
        };
        let mouse_mode = mouse_mode_name(session.mouse().mode());
        let brawl = session.brawl_enabled();
        let large_maze = maze_cols >= 10 || maze_rows >= 7;

        let mode_name = self.app.active_mode_name();
        let active_tab = menu_tab_name(self.app.active_tab());
        let (conn_state, your_slot, is_host, occupied_seats) = self.app.online_state_summary();
        let online_state = online_state_label(&conn_state);
        let your_slot_json = match your_slot {
            Some(slot) => slot.to_string(),
            None => String::from("null"),
        };
        let (replay_tick_json, replay_total_json, in_takeover) = match self.app.replay_tick_summary()
        {
            Some((cur, tot, tk)) => (cur.to_string(), tot.to_string(), tk),
            None => (String::from("null"), String::from("null"), false),
        };
        let ime_focused = self.app.has_active_text_field();
        let force_landscape = self.app.force_landscape_active();
        let (sound_pack, decoded_clips) = self
            .mixer
            .try_borrow()
            .map(|m| (m.active_pack_id().to_string(), m.decoded_clip_count()))
            .unwrap_or_else(|_| (String::from(DEFAULT_SKIN_PACK_ID), 0));

        format!(
            "{{\"booted\":true,\"menu_open\":{},\"mode\":{},\"active_tab\":\"{}\",\
             \"online_state\":\"{}\",\"your_slot\":{},\"is_host\":{},\"occupied_seats\":{},\
             \"replay_tick\":{},\"replay_total_ticks\":{},\"in_takeover\":{},\
             \"ime_focused\":{},\"force_landscape\":{},\
             \"tick\":{},\"round\":{},\"scores\":{},\
             \"tank_count\":{},\"alive_tanks\":{},\"maze_cols\":{},\"maze_rows\":{},\
             \"backing_width\":{},\"backing_height\":{},\
             \"skin_loaded\":{},\"skin_files_loaded\":{},\"skin_pack\":{},\
             \"sound_pack\":{},\"audio_decoded_clips\":{},\
             \"brawl\":{},\"large_maze\":{},\"mouse_mode\":\"{}\",\"cursor\":\"{}\",\"fps\":{:.2}}}",
            self.app.menu_open(),
            escape_json_string(mode_name),
            active_tab,
            online_state,
            your_slot_json,
            is_host,
            occupied_seats,
            replay_tick_json,
            replay_total_json,
            in_takeover,
            ime_focused,
            force_landscape,
            snap.tick(),
            snap.round_number(),
            scores_str,
            tanks.len(),
            alive_tanks,
            maze_cols,
            maze_rows,
            self.last_viewport.backing_width,
            self.last_viewport.backing_height,
            self.skin_loaded,
            self.skin_files_loaded,
            escape_json_string(&self.active_skin_pack_id),
            escape_json_string(&sound_pack),
            decoded_clips,
            brawl,
            large_maze,
            mouse_mode,
            cursor,
            fps,
        )
    }
}

/// Bootstraps the pure-Rust playable web client on `#<canvas_id>`.
#[wasm_bindgen]
pub fn boot_play_shell(canvas_id: &str) -> Result<(), JsValue> {
    crate::install_panic_hook();
    if ACTIVE_PLAY_SHELL.with(|slot| slot.borrow().upgrade().is_some()) {
        return Ok(());
    }

    let window = web_sys::window().ok_or_else(|| JsValue::from_str("Missing global Window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("Missing window.document"))?;
    let performance = window.performance();
    let element = document
        .get_element_by_id(canvas_id)
        .ok_or_else(|| JsValue::from_str(&format!("Canvas #{canvas_id} not found")))?;
    let canvas = element
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| JsValue::from_str(&format!("#{canvas_id} is not an HtmlCanvasElement")))?;

    let ime_input = document
        .get_element_by_id(IME_INPUT_ID)
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok());
    let replay_file_input = document
        .get_element_by_id(REPLAY_FILE_INPUT_ID)
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok());

    let perf_bits = performance.as_ref().map(|p| p.now().to_bits()).unwrap_or(0);
    let default_seed = splitmix64_nonzero(js_sys::Date::now().to_bits() ^ perf_bits);
    let loc = window.location();
    let search = loc.search().unwrap_or_default();
    let protocol = loc.protocol().unwrap_or_default();
    let host = loc.host().unwrap_or_default();
    let hostname = loc.hostname().unwrap_or_default();
    let is_loopback_origin = is_loopback_hostname(&hostname);
    let default_ws = derive_default_ws_url(&protocol, &host);
    let cfg = PlayBootConfig::from_search(&search, default_seed);
    if cfg.vfx {
        return crate::boot_vfx_showcase_shell(canvas_id, &search);
    }
    if cfg.bench {
        return crate::boot_bench_shell(canvas_id, &search);
    }

    let mut app = ClientApp::new(cfg.seed, None);
    app.set_default_ws_url(&default_ws);

    let is_coarse = window
        .match_media("(pointer: coarse) and (hover: none)")
        .ok()
        .flatten()
        .map(|mql| mql.matches())
        .unwrap_or(false);
    if is_coarse {
        app.set_coarse_pointer_device(true);
    }

    // Restore browser-authoritative localStorage preferences first, then tab-scoped session
    // lobby defaults, so explicit URL query parameters always take top priority.
    let mut restored_local_prefs = false;
    let mut initial_local_replays: Vec<BrowserLocalReplay> = Vec::new();
    if let Ok(Some(storage)) = window.local_storage() {
        let saved_prefs_opt = storage
            .get_item(STORAGE_PREFS_KEY)
            .ok()
            .flatten()
            .filter(|s| looks_like_nonempty_json_object(s))
            .or_else(|| {
                let legacy = storage
                    .get_item("tt4399_rust_prefs")
                    .ok()
                    .flatten()
                    .filter(|s| looks_like_nonempty_json_object(s))?;
                let _ = storage.set_item(STORAGE_PREFS_KEY, &legacy);
                let _ = storage.remove_item("tt4399_rust_prefs");
                Some(legacy)
            });
        if let Some(saved_json) = saved_prefs_opt {
            app.apply_preferences_json(&saved_json);
            restored_local_prefs = true;
        }
        if let Ok(Some(saved_ring_json)) = storage.get_item(STORAGE_LOCAL_REPLAYS_V1_KEY) {
            initial_local_replays = parse_local_replay_ring_json(&saved_ring_json);
        }
    }

    let mut initial_saved_reconnect: Option<ReconnectSessionRecord> = None;
    if let Ok(Some(ss)) = window.session_storage() {
        if let Ok(Some(raw_session)) = ss.get_item(SESSION_RECONNECT_V1_KEY) {
            if let Some(saved) = decode_reconnect_session_json(&raw_session) {
                app.apply_saved_session_lobby_defaults(
                    &saved.ws_url,
                    &saved.room_id,
                    &saved.player_name,
                );
                initial_saved_reconnect = Some(saved);
            } else {
                let _ = ss.remove_item(SESSION_RECONNECT_V1_KEY);
            }
        }
    }

    cfg.apply_to_app(&mut app, true);

    if !initial_local_replays.is_empty() {
        let initial_catalog = build_merged_replay_catalog_json(&initial_local_replays, "[]");
        app.set_replays_catalog_json(&initial_catalog);
    }

    let painter = crate::WebCanvas2dPainter::new(document.clone(), canvas.clone())?;
    let mixer = crate::WebAudioMixer::new(window.clone());
    let initial_vp = Viewport::compute(960.0, 640.0, 1.0, DESKTOP_MAX_DPR);
    let skin_paths = default_4399_skin_paths();
    let skin_loader = Rc::new(RefCell::new(PendingSkinLoader::new(skin_paths.len())));

    let state = Rc::new(RefCell::new(PlayShellState {
        window: window.clone(),
        document: document.clone(),
        performance,
        canvas: canvas.clone(),
        ime_input,
        replay_file_input,
        portrait_input: None,
        portrait_pick_key: None,
        painter,
        mixer,
        boot_cfg: cfg,
        app,
        is_loopback_origin,
        server_loopback_storage_denied: false,
        local_prefs_mutated_since_boot: false,
        local_replay_ring: initial_local_replays,
        latest_server_replays_json: String::from("[]"),
        in_flight_replay_digests: HashSet::new(),
        last_saved_reconnect_session: initial_saved_reconnect,
        last_viewport: initial_vp,
        last_render_ms: None,
        raf_handle: None,
        applied_cursor: "",
        ema_dt_ms: 0.0,
        skin_loaded: false,
        skin_files_loaded: 0,
        default_skin_pack: None,
        default_skin: None,
        skin_build: None,
        active_skin_pack_id: String::from(DEFAULT_SKIN_PACK_ID),
        skin_pack_generation: 1,
        pending_custom_skin: None,
        pending_skins: Some(skin_loader.clone()),
        active_ws: None,
        retired_sockets: Vec::new(),
        ws_generation: 1,
        ws_last_error_gen: None,
        ime_active_field_id: None,
        ime_composing: false,
        ime_last_rect_bits: None,
        force_landscape: false,
        orientation: display::Orientation::Idle,
        ui_fallback_touch_id: None,
        last_download_blob_url: None,
        in_flight_js_closures: HashMap::with_capacity(64),
        retired_js_closures: Vec::new(),
        in_flight_ev_closures: HashMap::with_capacity(16),
        retired_ev_closures: Vec::new(),
        next_cb_id: 1,
    }));

    ACTIVE_PLAY_SHELL.with(|slot| {
        *slot.borrow_mut() = Rc::downgrade(&state);
    });

    if let Ok(mut st) = state.try_borrow_mut() {
        st.refresh_safe_area_insets();
        if let Some(entry) = st.window.local_storage().ok().flatten()
            .and_then(|s| s.get_item(STORAGE_LARGE_REPLAY_V1_KEY).ok().flatten())
            .and_then(|s| unpack_large_replay(&s)) {
            upsert_local_replay_ring(&mut st.local_replay_ring,entry);
            st.refresh_merged_replay_catalog();
        }
    }
    pump_after_app_mutation(&state);

    // Immediately paint frame 0 in vector mode (0 ms blank screen wait).
    if !document.hidden() {
        if let Ok(mut st) = state.try_borrow_mut() {
            st.render_now(None);
        }
        pump_after_app_mutation(&state);
    }

    let raf_fn: Rc<OnceCell<js_sys::Function>> = Rc::new(OnceCell::new());
    {
        let state_raf = state.clone();
        let win_raf = window.clone();
        let doc_raf = document.clone();
        let raf_fn_self = raf_fn.clone();
        let closure = Closure::<dyn FnMut(f64)>::own_assert_unwind_safe(move |now_ms: f64| {
            if doc_raf.hidden() {
                if let Ok(mut st) = state_raf.try_borrow_mut() {
                    st.raf_handle = None;
                    st.handle_blur_or_hidden();
                }
                pump_after_app_mutation(&state_raf);
                return;
            }

            let mut did_render = false;
            let queued_custom;
            {
                let Ok(mut st) = state_raf.try_borrow_mut() else {
                    return;
                };
                st.raf_handle = None;
                queued_custom = st.pump_skin_build();

                let min_interval = st.app.session().pacing().min_frame_interval_ms();
                let should_render = match (min_interval, st.last_render_ms) {
                    (Some(min_dt), Some(prev_ms)) if now_ms >= prev_ms => {
                        (now_ms - prev_ms) >= min_dt * 0.92
                    }
                    _ => true,
                };

                if should_render {
                    st.render_now(Some(now_ms));
                    did_render = true;
                }
            }

            if let Some((win, custom_id, custom_base, base_pack, gen)) = queued_custom {
                start_custom_skin_overlay_load(&state_raf, win, custom_id, custom_base, base_pack, gen);
            }
            if did_render {
                pump_after_app_mutation(&state_raf);
            }
            schedule_next_raf(&win_raf, &doc_raf, &state_raf, &raf_fn_self);
        });
        let js_func: js_sys::Function = closure
            .as_js_value()
            .unchecked_ref::<js_sys::Function>()
            .clone();
        let _ = raf_fn.set(js_func);
        closure.forget();
    }

    install_dom_listeners(&window, &document, &canvas, &state, &raf_fn)?;
    start_pure_rust_skin_loader(window.clone(), Rc::downgrade(&state), skin_loader);
    fetch_initial_server_preferences(&state, restored_local_prefs);
    restore_saved_portraits(&state);
    refresh_server_catalogs(&state);
    flush_pending_replays_from_storage(&state);
    schedule_next_raf(&window, &document, &state, &raf_fn);

    Ok(())
}

/// Read-only diagnostic summary of the active `play_shell` session (0 cost during normal frames).
#[wasm_bindgen]
pub fn play_shell_status_json() -> String {
    ACTIVE_PLAY_SHELL.with(|slot| {
        if let Some(state_rc) = slot.borrow().upgrade() {
            if let Ok(st) = state_rc.try_borrow() {
                return st.status_json();
            }
        }
        String::from("{\"booted\":false}")
    })
}

fn schedule_next_raf(
    window: &Window,
    document: &Document,
    state: &Rc<RefCell<PlayShellState>>,
    raf_fn: &Rc<OnceCell<js_sys::Function>>,
) {
    if document.hidden() {
        return;
    }
    let already_pending = state
        .try_borrow()
        .map(|st| st.raf_handle.is_some())
        .unwrap_or(true);
    if already_pending {
        return;
    }
    if let Some(func) = raf_fn.get() {
        if let Ok(handle) = window.request_animation_frame(func) {
            if let Ok(mut st) = state.try_borrow_mut() {
                st.raf_handle = Some(handle);
            }
        }
    }
}

/// Re-entrancy-safe post-action pump: drains `SoundCue`s, `HostCommand`s, IME focus geometry, and
/// cursor CSS while releasing the `RefCell` borrow before invoking external DOM / network / audio calls.
fn pump_after_app_mutation(state_rc: &Rc<RefCell<PlayShellState>>) {
    for _round in 0..MAX_SIDE_EFFECT_ROUNDS {
        let (mixer, cues, cmds, ime_spec) = {
            let Ok(mut st) = state_rc.try_borrow_mut() else {
                return;
            };
            st.gc_retired_closures();
            let vp = st.compute_current_viewport();
            st.last_viewport = vp;
            st.sync_cursor();
            let cues = st.app.drain_sound_cues();
            let cmds = st.app.drain_host_commands();
            let ime_spec = st.app.ime_focus_spec(vp);
            (st.mixer.clone(), cues, cmds, ime_spec)
        };

        if !cues.is_empty() {
            dispatch_sound_cues(&mixer, cues);
        }
        sync_ime_element(state_rc, ime_spec);

        if cmds.is_empty() {
            break;
        }
        for cmd in cmds {
            execute_host_command(state_rc, cmd);
        }
    }
}

fn dispatch_sound_cues(mixer: &Rc<RefCell<crate::WebAudioMixer>>, cues: Vec<SoundCue>) {
    let custom_pack_active = mixer
        .try_borrow()
        .map(|m| !m.active_pack_id().eq_ignore_ascii_case(DEFAULT_SKIN_PACK_ID))
        .unwrap_or(false);

    for cue in cues {
        match cue {
            SoundCue::Play { clip, volume } => {
                if custom_pack_active || !clip.is_builtin_silent_placeholder() {
                    crate::WebAudioMixer::play_stem(mixer, clip.stem(), volume);
                }
            }
            SoundCue::StartLoop {
                owner,
                clip,
                volume,
            } => {
                if let Ok(mut m) = mixer.try_borrow_mut() {
                    m.start_loop(owner, clip.stem(), volume);
                }
            }
            SoundCue::StopLoop { owner, clip } => {
                if let Ok(mut m) = mixer.try_borrow_mut() {
                    m.stop_loop(owner, clip.stem());
                }
            }
            SoundCue::StopAllLoops => {
                if let Ok(mut m) = mixer.try_borrow_mut() {
                    m.stop_all_loops();
                }
            }
        }
    }
}

fn sync_ime_element(state_rc: &Rc<RefCell<PlayShellState>>, spec: Option<ImeFocusSpec>) {
    enum DomImeOp {
        None,
        Activate {
            input: HtmlInputElement,
            css_text: Option<String>,
            max_len: Option<i32>,
            set_val: Option<String>,
            focus_now: bool,
        },
        Park {
            input: HtmlInputElement,
            blur_now: bool,
        },
    }

    let op = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        let Some(input) = st.ime_input.clone() else {
            return;
        };

        match spec {
            Some(spec) => {
                let (raw_w, raw_h) = st.raw_window_css_size();
                let rotated = st.is_soft_landscape_rotated(raw_w, raw_h);
                let (sx, sy, sw, sh) = map_ime_rect_to_screen(&spec, raw_w, rotated);
                let rect_key = (sx.to_bits(), sy.to_bits(), sw.to_bits(), sh.to_bits(), true);
                let css_text = if st.ime_last_rect_bits != Some(rect_key) {
                    st.ime_last_rect_bits = Some(rect_key);
                    Some(format!(
                        "position:fixed;left:{sx:.1}px;top:{sy:.1}px;width:{sw:.1}px;height:{sh:.1}px;\
                         opacity:0.01;pointer-events:auto;border:0;padding:0;margin:0;outline:none;\
                         background:transparent;color:transparent;caret-color:transparent;\
                         font-size:16px;z-index:20;"
                    ))
                } else {
                    None
                };

                let desired_max = if spec.max_chars > 0 {
                    Some((spec.max_chars.min(512)) as i32)
                } else {
                    None
                };

                let switched_field = st.ime_active_field_id != Some(spec.field_id);
                if switched_field {
                    st.ime_active_field_id = Some(spec.field_id);
                    st.ime_composing = false;
                    DomImeOp::Activate {
                        input,
                        css_text,
                        max_len: desired_max,
                        set_val: Some(spec.value),
                        focus_now: true,
                    }
                } else {
                    let set_val = if !st.ime_composing && input.value() != spec.value {
                        Some(spec.value)
                    } else {
                        None
                    };
                    let input_el: &Element = input.as_ref();
                    let is_focused = st.document.active_element().as_ref() == Some(input_el);
                    DomImeOp::Activate {
                        input,
                        css_text,
                        max_len: desired_max,
                        set_val,
                        focus_now: !is_focused,
                    }
                }
            }
            None => {
                let was_active = st.ime_active_field_id.is_some()
                    || st.ime_last_rect_bits.map(|b| b.4).unwrap_or(false);
                if was_active {
                    st.ime_active_field_id = None;
                    st.ime_composing = false;
                    st.ime_last_rect_bits = Some((0, 0, 0, 0, false));
                    let input_el: &Element = input.as_ref();
                    let is_focused = st.document.active_element().as_ref() == Some(input_el);
                    DomImeOp::Park {
                        input,
                        blur_now: is_focused,
                    }
                } else {
                    DomImeOp::None
                }
            }
        }
    };

    match op {
        DomImeOp::None => {}
        DomImeOp::Activate {
            input,
            css_text,
            max_len,
            set_val,
            focus_now,
        } => {
            if let Some(css) = css_text {
                input.style().set_css_text(&css);
            }
            if let Some(ml) = max_len {
                if input.max_length() != ml {
                    input.set_max_length(ml);
                }
            }
            if let Some(val) = set_val {
                let utf16_len = val.encode_utf16().count() as u32;
                input.set_value(&val);
                let _ = input.set_selection_range(utf16_len, utf16_len);
            }
            if focus_now {
                let html_el: &HtmlElement = input.as_ref();
                let _ = html_el.focus();
            }
        }
        DomImeOp::Park { input, blur_now } => {
            input.style().set_css_text(
                "position:fixed;left:-9999px;top:0;width:1px;height:1px;\
                 opacity:0;pointer-events:none;border:0;padding:0;margin:0;font-size:16px;",
            );
            if blur_now {
                let html_el: &HtmlElement = input.as_ref();
                let _ = html_el.blur();
            }
        }
    }
}

fn execute_host_command(state_rc: &Rc<RefCell<PlayShellState>>, cmd: HostCommand) {
    match cmd {
        HostCommand::WsConnect { ws_url } => {
            connect_websocket(state_rc, &ws_url);
        }
        HostCommand::WsSendBinary(bytes) => {
            if let Ok(st) = state_rc.try_borrow() {
                if let Some(ref active) = st.active_ws {
                    if active.socket.ready_state() == WebSocket::OPEN {
                        let _ = active.socket.send_with_u8_array(&bytes);
                    }
                }
            }
        }
        HostCommand::WsDisconnect => {
            if let Ok(mut st) = state_rc.try_borrow_mut() {
                st.teardown_active_ws();
                st.last_saved_reconnect_session = None;
                if let Ok(Some(ss)) = st.window.session_storage() {
                    let _ = ss.remove_item(SESSION_RECONNECT_V1_KEY);
                }
            }
        }
        HostCommand::CopyText(text) => {
            copy_text_to_clipboard(state_rc, text);
        }
        HostCommand::PickPortrait { key } => open_portrait_picker(state_rc, key),
        HostCommand::DecodePortrait { key, generation, bytes } => decode_portrait_bytes(state_rc, key, generation, &bytes),
        HostCommand::SavePortrait { seat, bytes } => save_portrait(state_rc, seat, &bytes),
        HostCommand::OpenReplayFilePicker => {
            let input_opt = state_rc
                .try_borrow()
                .ok()
                .and_then(|st| st.replay_file_input.clone());
            if let Some(input) = input_opt {
                input.set_value("");
                let html_el: &HtmlElement = input.as_ref();
                html_el.click();
            }
        }
        HostCommand::DownloadReplay { filename, bytes } => {
            download_replay_blob(state_rc, &filename, &bytes);
        }
        HostCommand::UploadAutoReplay { tag, bytes } => {
            upload_auto_replay(state_rc, tag, bytes.to_vec());
        }
        HostCommand::FetchReplayUrl { url, title } => {
            fetch_replay_from_url(state_rc, &url, title);
        }
        HostCommand::RefreshServerCatalogs => {
            refresh_server_catalogs(state_rc);
        }
        HostCommand::SelectSkinPack { id, base_url } => {
            select_skin_pack(state_rc, &id, &base_url);
        }
        HostCommand::SelectSoundPack { id, base_url } => {
            let mixer_opt = state_rc.try_borrow().ok().map(|st| st.mixer.clone());
            if let Some(mixer) = mixer_opt {
                let clean_id = id.trim();
                let is_default = clean_id.is_empty()
                    || clean_id.eq_ignore_ascii_case(DEFAULT_SKIN_PACK_ID)
                    || clean_id.eq_ignore_ascii_case("default");
                let base_opt = if is_default || base_url.trim().is_empty() {
                    None
                } else {
                    Some(base_url.trim())
                };
                crate::WebAudioMixer::set_sound_pack(
                    &mixer,
                    if is_default {
                        DEFAULT_SKIN_PACK_ID
                    } else {
                        clean_id
                    },
                    base_opt,
                );
            }
        }
        HostCommand::SavePreferencesJson(json) => {
            save_preferences_dual(state_rc, &json);
        }
        HostCommand::SetAudioVolume { muted, volume } => {
            if let Ok(st) = state_rc.try_borrow() {
                if let Ok(mut m) = st.mixer.try_borrow_mut() {
                    m.set_muted(muted);
                    m.set_volume(volume);
                }
            }
        }
        HostCommand::ToggleMobileLandscape => display::toggle_landscape(state_rc),
        HostCommand::ToggleFullscreen => {
            toggle_host_fullscreen(state_rc);
        }
        HostCommand::RequestForceLandscape(enable) => {
            apply_force_landscape(state_rc, enable);
        }
        HostCommand::TriggerHapticMs(ms) => {
            if let Ok(st) = state_rc.try_borrow() {
                trigger_haptic_ms(&st.window, ms);
            }
        }
    }
}

fn spawn_promise_pair<F, G>(
    state_rc: &Rc<RefCell<PlayShellState>>,
    promise: &js_sys::Promise,
    mut on_ok: F,
    mut on_err: G,
) where
    F: FnMut(Rc<RefCell<PlayShellState>>, JsValue) + 'static,
    G: FnMut(Rc<RefCell<PlayShellState>>, JsValue) + 'static,
{
    let (ok_id, err_id) = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        (st.alloc_cb_id(), st.alloc_cb_id())
    };

    let weak_ok = Rc::downgrade(state_rc);
    let ok_closure = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
        if let Some(rc) = weak_ok.upgrade() {
            on_ok(rc.clone(), val);
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.retire_js_pair(ok_id, err_id);
            };
        }
    });

    let weak_err = Rc::downgrade(state_rc);
    let err_closure = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |err: JsValue| {
        if let Some(rc) = weak_err.upgrade() {
            on_err(rc.clone(), err);
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.retire_js_pair(ok_id, err_id);
            };
        }
    });

    let _ = promise.then2(&ok_closure, &err_closure);
    if let Ok(mut st) = state_rc.try_borrow_mut() {
        st.in_flight_js_closures.insert(ok_id, ok_closure);
        st.in_flight_js_closures.insert(err_id, err_closure);
    }
}

fn connect_websocket(state_rc: &Rc<RefCell<PlayShellState>>, ws_url: &str) {
    let target_url = ws_url.trim();
    if target_url.is_empty() {
        if let Ok(mut st) = state_rc.try_borrow_mut() {
            st.teardown_active_ws();
            st.app.on_ws_closed("联机服务器地址为空");
        }
        return;
    }

    let gen = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        // Before opening the WebSocket (so it executes before `on_ws_open()` builds `JoinRoom`),
        // seed tab-scoped reconnect token from `sessionStorage` if normalized `(ws_url, room_id)`
        // and `role` match, or purge stale sessionStorage if target `(ws_url, room_id)` changed.
        let (target_ws, target_room, target_role) = st.app.online_connection_target();
        let target_ws_owned = target_ws.to_string();
        let target_room_owned = target_room.to_string();
        let target_role_str = seat_role_tag(&target_role);
        let norm_ws = normalize_ws_url(&target_ws_owned);
        let norm_room = normalize_room_id(&target_room_owned);

        let mut clear_cached_reconnect = false;
        if let Ok(Some(ss)) = st.window.session_storage() {
            if let Ok(Some(raw_saved)) = ss.get_item(SESSION_RECONNECT_V1_KEY) {
                match decode_reconnect_session_json(&raw_saved) {
                    Some(saved) if saved.ws_url == norm_ws && saved.room_id == norm_room => {
                        if saved.role == target_role_str {
                            let _ = st.app.seed_reconnect_token_if_matching(
                                &target_ws_owned,
                                &target_room_owned,
                                target_role,
                                saved.token,
                            );
                        }
                    }
                    _ => {
                        let _ = ss.remove_item(SESSION_RECONNECT_V1_KEY);
                        clear_cached_reconnect = true;
                    }
                }
            }
        }
        if clear_cached_reconnect {
            st.last_saved_reconnect_session = None;
        }

        st.teardown_active_ws();
        st.ws_generation = st.ws_generation.wrapping_add(1);
        st.ws_generation
    };

    let socket = match WebSocket::new(target_url) {
        Ok(ws) => ws,
        Err(_) => {
            if let Ok(mut st) = state_rc.try_borrow_mut() {
                st.app.on_ws_closed("无效的 WebSocket 地址");
            }
            return;
        }
    };
    socket.set_binary_type(BinaryType::Arraybuffer);

    let weak_open = Rc::downgrade(state_rc);
    let on_open = Closure::<dyn FnMut(Event)>::own_assert_unwind_safe(move |_ev: Event| {
        let Some(rc) = weak_open.upgrade() else {
            return;
        };
        let valid = {
            let Ok(mut st) = rc.try_borrow_mut() else {
                return;
            };
            if st.ws_generation != gen {
                false
            } else {
                st.app.on_ws_open();
                true
            }
        };
        if valid {
            pump_after_app_mutation(&rc);
        }
    });

    let weak_msg = Rc::downgrade(state_rc);
    let on_message =
        Closure::<dyn FnMut(MessageEvent)>::own_assert_unwind_safe(move |ev: MessageEvent| {
            let Some(rc) = weak_msg.upgrade() else {
                return;
            };
            let data = ev.data();
            let bytes = if data.is_instance_of::<js_sys::ArrayBuffer>() {
                js_sys::Uint8Array::new(&data).to_vec()
            } else {
                return;
            };
            let valid = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                if st.ws_generation != gen {
                    false
                } else {
                    let now_ms = st.now_ms();
                    st.app.on_ws_binary(&bytes, now_ms);
                    let active_rec =
                        st.app
                            .active_reconnect_session()
                            .and_then(|(ws, room, name, role, token)| {
                                let clean_ws = normalize_ws_url(ws);
                                let clean_room = normalize_room_id(room);
                                if token == 0 || clean_ws.is_empty() || clean_room.is_empty() {
                                    None
                                } else {
                                    Some(ReconnectSessionRecord {
                                        ws_url: clean_ws,
                                        room_id: clean_room,
                                        player_name: name.trim().to_string(),
                                        role: seat_role_tag(&role).to_string(),
                                        token,
                                    })
                                }
                            });
                    match active_rec {
                        Some(rec) => {
                            if st.last_saved_reconnect_session.as_ref() != Some(&rec) {
                                let encoded = encode_reconnect_session_json(&rec);
                                if let Ok(Some(ss)) = st.window.session_storage() {
                                    let _ = ss.set_item(SESSION_RECONNECT_V1_KEY, &encoded);
                                }
                                st.last_saved_reconnect_session = Some(rec);
                            }
                        }
                        None => {
                            st.last_saved_reconnect_session = None;
                            if let Ok(Some(ss)) = st.window.session_storage() {
                                let _ = ss.remove_item(SESSION_RECONNECT_V1_KEY);
                            }
                        }
                    }
                    true
                }
            };
            if valid {
                pump_after_app_mutation(&rc);
            }
        });

    let weak_err = Rc::downgrade(state_rc);
    let on_error = Closure::<dyn FnMut(Event)>::own_assert_unwind_safe(move |_ev: Event| {
        if let Some(rc) = weak_err.upgrade() {
            if let Ok(mut st) = rc.try_borrow_mut() {
                if st.ws_generation == gen {
                    st.ws_last_error_gen = Some(gen);
                }
            };
        }
    });

    let weak_close = Rc::downgrade(state_rc);
    let on_close =
        Closure::<dyn FnMut(CloseEvent)>::own_assert_unwind_safe(move |ev: CloseEvent| {
            let Some(rc) = weak_close.upgrade() else {
                return;
            };
            let valid = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                if st.ws_generation != gen {
                    false
                } else {
                    // Retire socket wrapper so `on_close` closure isn't dropped mid-execution.
                    st.ws_generation = st.ws_generation.wrapping_add(1);
                    if let Some(old) = st.active_ws.take() {
                        old.detach_and_close();
                        st.retired_sockets.push(old);
                    }
                    let raw_reason = ev.reason();
                    let reason = if !raw_reason.trim().is_empty() {
                        raw_reason
                    } else if st.ws_last_error_gen == Some(gen) {
                        format!("连接中断 (code {})", ev.code())
                    } else {
                        format!("连接已关闭 (code {})", ev.code())
                    };
                    st.app.on_ws_closed(&reason);
                    true
                }
            };
            if valid {
                pump_after_app_mutation(&rc);
            }
        });

    socket.set_onopen(Some(on_open.as_js_value().unchecked_ref()));
    socket.set_onmessage(Some(on_message.as_js_value().unchecked_ref()));
    socket.set_onerror(Some(on_error.as_js_value().unchecked_ref()));
    socket.set_onclose(Some(on_close.as_js_value().unchecked_ref()));

    if let Ok(mut st) = state_rc.try_borrow_mut() {
        if st.ws_generation == gen {
            st.active_ws = Some(ActiveWebSocket {
                socket,
                _on_open: on_open,
                _on_message: on_message,
                _on_error: on_error,
                _on_close: on_close,
            });
        } else {
            let _ = socket.close();
        }
    }
}

fn copy_text_to_clipboard(state_rc: &Rc<RefCell<PlayShellState>>, text: String) {
    let (window, document) = {
        let Ok(st) = state_rc.try_borrow() else {
            return;
        };
        (st.window.clone(), st.document.clone())
    };

    // Safely inspect `navigator.clipboard` via `Reflect` because non-HTTPS LAN origins
    // (`http://192.168.x.x:8080`) leave `navigator.clipboard` as `undefined`.
    let nav = window.navigator();
    let clip_opt = js_sys::Reflect::get(nav.as_ref(), &JsValue::from_str("clipboard"))
        .ok()
        .filter(|v| !v.is_undefined() && !v.is_null())
        .and_then(|v| v.dyn_into::<Clipboard>().ok());

    if let Some(clipboard) = clip_opt {
        let promise = clipboard.write_text(&text);
        let fallback_doc = document;
        let fallback_text = text.clone();
        spawn_promise_pair(
            state_rc,
            &promise,
            move |rc, _val| {
                if let Ok(mut st) = rc.try_borrow_mut() {
                    st.app.show_toast("邀请链接已复制到剪贴板");
                }
            },
            move |rc, _err| {
                let copied = fallback_exec_command_copy(&fallback_doc, &fallback_text);
                if let Ok(mut st) = rc.try_borrow_mut() {
                    if copied {
                        st.app.show_toast("邀请链接已复制到剪贴板");
                    } else {
                        st.app.show_toast("剪贴板复制受限，请手动复制地址栏");
                    }
                }
                pump_after_app_mutation(&rc);
            },
        );
    } else {
        let copied = fallback_exec_command_copy(&document, &text);
        if let Ok(mut st) = state_rc.try_borrow_mut() {
            if copied {
                st.app.show_toast("邀请链接已复制到剪贴板");
            } else {
                st.app.show_toast("剪贴板复制受限，请手动复制地址栏");
            }
        }
        pump_after_app_mutation(state_rc);
    }
}

fn fallback_exec_command_copy(document: &Document, text: &str) -> bool {
    let Some(body) = document.body() else {
        return false;
    };
    let Ok(el) = document.create_element("textarea") else {
        return false;
    };
    let Ok(ta) = el.dyn_into::<HtmlTextAreaElement>() else {
        return false;
    };
    ta.set_value(text);
    ta.style().set_css_text(
        "position:fixed;left:-9999px;top:0;width:1px;height:1px;opacity:0;pointer-events:none;",
    );
    let ta_el: &Element = ta.as_ref();
    if body.insert_adjacent_element("beforeend", ta_el).is_err() {
        return false;
    }
    let ta_html: &HtmlElement = ta.as_ref();
    let _ = ta_html.focus();
    ta.select();
    let ok = js_sys::Reflect::get(document.as_ref(), &JsValue::from_str("execCommand"))
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| f.call1(document.as_ref(), &JsValue::from_str("copy")).ok())
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    ta_el.remove();
    ok
}

fn toggle_host_fullscreen(state_rc: &Rc<RefCell<PlayShellState>>) {
    let window = {
        let Ok(st) = state_rc.try_borrow() else {
            return;
        };
        st.window.clone()
    };

    let is_desktop = js_sys::Reflect::get(window.as_ref(), &JsValue::from_str("__TANK_DESKTOP__"))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if is_desktop {
        if let Ok(ipc) = js_sys::Reflect::get(window.as_ref(), &JsValue::from_str("ipc")) {
            if let Ok(post_fn) = js_sys::Reflect::get(&ipc, &JsValue::from_str("postMessage"))
                .and_then(|v| v.dyn_into::<js_sys::Function>())
            {
                let _ = post_fn.call1(&ipc, &JsValue::from_str("toggle_fullscreen"));
                return;
            }
        }
    }

    display::toggle_fullscreen(state_rc);
}

fn apply_force_landscape(state_rc: &Rc<RefCell<PlayShellState>>, enable: bool) {
    let document = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        st.force_landscape = enable;
        st.app.set_force_landscape_active(enable);
        st.document.clone()
    };
    if let Some(body) = document.body() {
        let body_el: &Element = body.as_ref();
        let _ = body_el.class_list().toggle_with_force("force-landscape", enable);
    }
    if let Ok(mut st) = state_rc.try_borrow_mut() {
        st.refresh_safe_area_insets();
        st.ime_last_rect_bits = None;
    }
}

fn trigger_haptic_ms(window: &Window, ms: u32) {
    if ms == 0 {
        return;
    }
    let nav = window.navigator();
    if let Ok(vib_val) = js_sys::Reflect::get(nav.as_ref(), &JsValue::from_str("vibrate")) {
        if let Ok(vib_fn) = vib_val.dyn_into::<js_sys::Function>() {
            let _ = vib_fn.call1(nav.as_ref(), &JsValue::from_f64(f64::from(ms)));
        }
    }
}

fn fetch_initial_server_preferences(
    state_rc: &Rc<RefCell<PlayShellState>>,
    restored_local_prefs: bool,
) {
    let window = {
        let Ok(st) = state_rc.try_borrow() else {
            return;
        };
        if st.server_loopback_storage_denied {
            return;
        }
        st.window.clone()
    };

    let promise = window.fetch_with_str("/api/preferences");
    spawn_promise_pair(
        state_rc,
        &promise,
        move |rc, resp_val| {
            let Ok(resp) = resp_val.dyn_into::<Response>() else {
                return;
            };
            if resp.status() == 403 {
                promote_replay_and_outbox_to_browser_local_ring(&rc, None, true);
                pump_after_app_mutation(&rc);
                return;
            }
            if !resp.ok() {
                return;
            }
            let Ok(text_promise) = resp.text() else {
                return;
            };
            spawn_promise_pair(
                &rc,
                &text_promise,
                move |rc2, text_val| {
                    let Some(text) = text_val.as_string() else {
                        return;
                    };
                    if looks_like_nonempty_json_object(&text) {
                        let win_opt = {
                            let Ok(mut st) = rc2.try_borrow_mut() else {
                                return;
                            };
                            let local_prefs_empty = st
                                .window
                                .local_storage()
                                .ok()
                                .flatten()
                                .and_then(|s| s.get_item(STORAGE_PREFS_KEY).ok().flatten())
                                .map(|v| !looks_like_nonempty_json_object(&v))
                                .unwrap_or(!restored_local_prefs);
                            let allow_overwrite = !st.local_prefs_mutated_since_boot
                                && (st.is_loopback_origin || local_prefs_empty);
                            if !allow_overwrite {
                                None
                            } else {
                                st.app.apply_preferences_json(&text);
                                if st.active_ws.is_none() {
                                    if let Ok(Some(ss)) = st.window.session_storage() {
                                        if let Ok(Some(raw_ss)) =
                                            ss.get_item(SESSION_RECONNECT_V1_KEY)
                                        {
                                            if let Some(saved) =
                                                decode_reconnect_session_json(&raw_ss)
                                            {
                                                st.app.apply_saved_session_lobby_defaults(
                                                    &saved.ws_url,
                                                    &saved.room_id,
                                                    &saved.player_name,
                                                );
                                            }
                                        }
                                    }
                                }
                                // Preserve explicit URL params (without restarting an autostarted match).
                                let boot_cfg = st.boot_cfg.clone();
                                if !boot_cfg.autostart {
                                    boot_cfg.apply_to_app(&mut st.app, false);
                                } else if let Some(mode) = boot_cfg.mouse_mode {
                                    st.app.session_mut().mouse_mut().set_mode(mode);
                                }
                                Some(st.window.clone())
                            }
                        };
                        if let Some(win) = win_opt {
                            if let Ok(Some(storage)) = win.local_storage() {
                                let _ = storage.set_item(STORAGE_PREFS_KEY, text.trim());
                            }
                            pump_after_app_mutation(&rc2);
                        }
                    } else if restored_local_prefs {
                        // Disk `logs/preferences.json` was empty `{}`; backfill it on loopback only.
                        let exported = rc2.try_borrow().ok().and_then(|st| {
                            if !st.server_loopback_storage_denied && st.is_loopback_origin {
                                Some(st.app.export_preferences_json())
                            } else {
                                None
                            }
                        });
                        if let Some(json) = exported {
                            if looks_like_nonempty_json_object(&json) {
                                post_preferences_to_server(&rc2, &json);
                            }
                        }
                    }
                },
                |_rc2, _err| {},
            );
        },
        |_rc, _err| {},
    );
}

fn save_preferences_dual(state_rc: &Rc<RefCell<PlayShellState>>, json: &str) {
    let should_post = if let Ok(mut st) = state_rc.try_borrow_mut() {
        st.local_prefs_mutated_since_boot = true;
        let local_saved = st.window.local_storage().ok().flatten()
            .is_some_and(|storage| storage.set_item(STORAGE_PREFS_KEY, json).is_ok());
        if !local_saved { st.app.show_toast("浏览器未能保存偏好（配额或隐私限制）；本页仍生效，远端页面关闭后可能丢失"); }
        !st.server_loopback_storage_denied
    } else {
        false
    };
    if should_post {
        post_preferences_to_server(state_rc, json);
    }
}

fn post_preferences_to_server(state_rc: &Rc<RefCell<PlayShellState>>, json: &str) {
    let window = {
        let Ok(st) = state_rc.try_borrow() else {
            return;
        };
        if st.server_loopback_storage_denied {
            return;
        }
        st.window.clone()
    };
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_body(&JsValue::from_str(json));
    let promise = window.fetch_with_str_and_init("/api/preferences", &init);
    spawn_promise_pair(
        state_rc,
        &promise,
        |rc, resp_val| {
            if let Ok(resp) = resp_val.dyn_into::<Response>() {
                if resp.status() == 403 {
                    promote_replay_and_outbox_to_browser_local_ring(&rc, None, true);
                    pump_after_app_mutation(&rc);
                }
            }
        },
        |_rc, _err| {},
    );
}

fn refresh_server_catalogs(state_rc: &Rc<RefCell<PlayShellState>>) {
    fetch_single_catalog(state_rc, "/api/bots", CatalogKind::Bots);
    fetch_single_catalog(state_rc, "/api/mods", CatalogKind::Mods);
    fetch_single_catalog(state_rc, "/api/replays", CatalogKind::Replays);
}

fn fetch_single_catalog(
    state_rc: &Rc<RefCell<PlayShellState>>,
    endpoint: &str,
    kind: CatalogKind,
) {
    let window = {
        let Ok(st) = state_rc.try_borrow() else {
            return;
        };
        st.window.clone()
    };
    let promise = window.fetch_with_str(endpoint);
    spawn_promise_pair(
        state_rc,
        &promise,
        move |rc, resp_val| {
            let Ok(resp) = resp_val.dyn_into::<Response>() else {
                return;
            };
            if !resp.ok() {
                return;
            }
            let Ok(text_promise) = resp.text() else {
                return;
            };
            spawn_promise_pair(
                &rc,
                &text_promise,
                move |rc2, text_val| {
                    let Some(json) = text_val.as_string() else {
                        return;
                    };
                    if let Ok(mut st) = rc2.try_borrow_mut() {
                        match kind {
                            CatalogKind::Bots => st.app.set_bot_catalog_json(&json),
                            CatalogKind::Mods => st.app.set_mods_catalog_json(&json),
                            CatalogKind::Replays => {
                                st.latest_server_replays_json = json;
                                st.refresh_merged_replay_catalog();
                            }
                        }
                    }
                    pump_after_app_mutation(&rc2);
                },
                |_rc2, _err| {},
            );
        },
        |_rc, _err| {},
    );
}

// localStorage.setItem is atomic per key even on quota failure. Never release
// the only durable copy (outbox) on the strength of an in-memory insertion.
trait ReplayStorage {
    fn read(&self, key: &str) -> Result<Option<String>, ()>;
    fn write(&self, key: &str, value: &str) -> bool;
    fn erase(&self, key: &str) -> bool;
}

impl ReplayStorage for web_sys::Storage {
    fn read(&self, key: &str) -> Result<Option<String>, ()> {
        self.get_item(key).map_err(|_| ())
    }
    fn write(&self, key: &str, value: &str) -> bool {
        self.set_item(key, value).is_ok()
    }
    fn erase(&self, key: &str) -> bool {
        self.remove_item(key).is_ok()
    }
}

fn read_outbox(storage: &impl ReplayStorage) -> Result<Vec<ReplayOutboxEntry>, ()> {
    Ok(storage.read(STORAGE_REPLAY_OUTBOX_V2_KEY)?
        .as_deref().map(parse_replay_outbox_json).unwrap_or_default())
}

fn persist_outbox_to_storage(storage: &impl ReplayStorage, outbox: &[ReplayOutboxEntry]) -> bool {
    if outbox.is_empty() {
        return storage.erase(STORAGE_REPLAY_OUTBOX_V2_KEY);
    }
    // Don't shrink to a suffix on quota: older unacknowledged siblings are not disposable.
    outbox.len() <= MAX_REPLAY_OUTBOX_ENTRIES
        && outbox.iter().all(|r| !r.bytes.is_empty() && r.bytes.len() <= MAX_REPLAY_STORAGE_ITEM_BYTES)
        && storage.write(STORAGE_REPLAY_OUTBOX_V2_KEY, &serialize_replay_outbox_json(outbox))
}

fn load_and_migrate_outbox(storage: &impl ReplayStorage) -> Vec<ReplayOutboxEntry> {
    let Ok(mut outbox) = read_outbox(storage) else {
        return Vec::new();
    };
    let mut legacy_keys = Vec::new();
    for key in [LEGACY_PENDING_REPLAYS_V1_KEY, LEGACY_TT4399_PENDING_REPLAYS_KEY] {
        if let Ok(Some(raw)) = storage.read(key) {
            let mut entries = parse_replay_outbox_json(&raw);
            if entries.is_empty() {
                entries = deserialize_pending_replays(&raw).into_iter()
                    .map(|(tag, bytes)| ReplayOutboxEntry { digest: fnv1a64_hex(&bytes), tag, bytes })
                    .collect();
            }
            if !entries.is_empty() {
                legacy_keys.push(key);
                for entry in entries {
                    if !outbox.iter().any(|e| e.digest == entry.digest) {
                        outbox.push(entry);
                    }
                }
            }
        }
    }
    // A failed legacy migration likewise leaves its source untouched for the next launch.
    if !legacy_keys.is_empty() && persist_outbox_to_storage(storage, &outbox) {
        for key in legacy_keys {
            storage.erase(key);
        }
    }
    outbox
}

fn upsert_replay_in_outbox_storage(storage: &impl ReplayStorage, entry: &ReplayOutboxEntry) -> bool {
    let Ok(mut outbox) = read_outbox(storage) else { return false };
    if outbox.iter().any(|e| e.digest == entry.digest) {
        return true;
    }
    outbox.push(entry.clone());
    persist_outbox_to_storage(storage, &outbox)
}

fn ack_replay_digest(storage: &impl ReplayStorage, digest: &str) -> bool {
    let Ok(mut outbox) = read_outbox(storage) else { return false };
    let before = outbox.len();
    outbox.retain(|e| !e.digest.eq_ignore_ascii_case(digest));
    before == outbox.len() || persist_outbox_to_storage(storage, &outbox)
}

// Emergency slot for a single large recording: 15 binary bits per safe BMP scalar, not
// base64's six. 4 MiB becomes ~4.27 MiB of UTF-16 rather than ~10.67 MiB. localStorage
// replacement is atomic; if even this fails all previous durable items and the RAM copy survive.
fn pack_large_replay(entry:&BrowserLocalReplay)->String {
    let mut out = format!("{}\n{}\n{}\n",entry.bytes.len(),entry.digest,sanitize_replay_tag(&entry.tag));
    let (mut acc,mut n)=(0u32,0u32);
    for &b in &entry.bytes {
        acc=(acc<<8)|u32::from(b); n+=8;
        if n>=15 {n-=15;out.push(char::from_u32(0x1000+((acc>>n)&0x7fff)).unwrap());}
    }
    if n>0 {out.push(char::from_u32(0x1000+((acc<<(15-n))&0x7fff)).unwrap());}
    out
}
fn unpack_large_replay(raw:&str)->Option<BrowserLocalReplay> {
    let mut p=raw.splitn(4,'\n');
    let len=p.next()?.parse::<usize>().ok()?;
    if len==0 || len>MAX_REPLAY_STORAGE_ITEM_BYTES{return None;}
    let digest=p.next()?; if !is_valid_digest_hex(digest){return None;}
    let tag=p.next()?; let encoded=p.next()?;
    let mut bytes=Vec::with_capacity(len);
    let (mut acc, mut n)=(0u32,0u32);
    let mut chars=0;
    for c in encoded.chars() {
        chars+=1;
        if chars>(len*8).div_ceil(15){return None;}
        let v=(c as u32).checked_sub(0x1000)?; if v>0x7fff{return None;}
        acc=(acc<<15)|v;n+=15;
        while n>=8 {n-=8;if bytes.len()<len {bytes.push((acc>>n) as u8);}}
    }
    if chars!=(len*8).div_ceil(15) || bytes.len()!=len || fnv1a64_hex(&bytes)!=digest {return None;}
    Some(BrowserLocalReplay{bytes,tag:sanitize_replay_tag(tag),digest:digest.to_owned()})
}

// Each record is a separate transfer: memory release is never mistaken for durable ACK.
// A full disk retains older saved entries; only the normal eight-record disk ring rotates.
// Keep memory separately accessible to playback/export even when storage is disabled.
fn retain_local_replay(
    storage: Option<&impl ReplayStorage>,
    memory: &mut Vec<BrowserLocalReplay>,
    entry: BrowserLocalReplay,
) -> bool {
    let digest = entry.digest.clone();
    upsert_local_replay_ring(memory, entry);
    let Some(storage) = storage else { return false };
    let Ok(old) = storage.read(STORAGE_LOCAL_REPLAYS_V1_KEY) else { return false };
    let mut disk = old.as_deref().map(parse_local_replay_ring_json).unwrap_or_default();
    if disk.iter().any(|r| r.digest == digest) {
        return true;
    }
    let Some(newest) = memory.first().filter(|r| r.digest == digest) else { return false };
    disk.truncate(MAX_PERSISTED_LOCAL_REPLAYS - 1);
    disk.insert(0, newest.clone());
    if storage.write(STORAGE_LOCAL_REPLAYS_V1_KEY, &serialize_local_replay_ring_json(&disk)) { return true; }
    // Do not commandeer the separate emergency slot for ordinary small clips.
    newest.bytes.len() > 3 * 1024 * 1024 && storage.write(STORAGE_LARGE_REPLAY_V1_KEY,&pack_large_replay(newest))
}

// All 403 paths use the same copy-then-ack operation. If quota allows only some
// items, ACK only those; others remain recoverable from their original outbox.
fn recover_denied_replays(
    storage: Option<&impl ReplayStorage>,
    memory: &mut Vec<BrowserLocalReplay>,
    extra: Option<BrowserLocalReplay>,
) -> (bool, bool) {
    let mut pending = storage.map(load_and_migrate_outbox).unwrap_or_default();
    if let Some(extra) = extra {
        if !pending.iter().any(|r| r.digest == extra.digest) {
            pending.push(extra);
        }
    }
    let changed = !pending.is_empty();
    let mut session_fallback = false;
    for entry in pending {
        let digest = entry.digest.clone();
        if retain_local_replay(storage, memory, entry) {
            if let Some(storage) = storage {
                ack_replay_digest(storage, &digest);
            }
        } else {
            session_fallback = true;
        }
    }
    (changed, session_fallback)
}

fn promote_replay_and_outbox_to_browser_local_ring(
    state_rc: &Rc<RefCell<PlayShellState>>,
    extra_entry: Option<BrowserLocalReplay>,
    notify_ui: bool,
) {
    if let Ok(mut st) = state_rc.try_borrow_mut() {
        st.server_loopback_storage_denied = true;
        let storage = st.window.local_storage().ok().flatten();
        let (changed, fallback) = recover_denied_replays(
            storage.as_ref(), &mut st.local_replay_ring, extra_entry,
        );
        if changed && notify_ui {
            st.refresh_merged_replay_catalog();
            if fallback {
                st.app.show_toast(QUOTA_TOAST_MSG);
            }
        }
    }
}

fn enqueue_replay_or_keep_local(state_rc: &Rc<RefCell<PlayShellState>>, entry: &ReplayOutboxEntry) {
    if let Ok(mut st) = state_rc.try_borrow_mut() {
        let storage = st.window.local_storage().ok().flatten();
        if !storage.as_ref().is_some_and(|s| upsert_replay_in_outbox_storage(s, entry)) {
            let saved = retain_local_replay(storage.as_ref(), &mut st.local_replay_ring, entry.clone());
            st.refresh_merged_replay_catalog();
            if !saved {
                st.app.show_toast(QUOTA_TOAST_MSG);
            }
        }
    }
}

fn flush_pending_replays_from_storage(state_rc: &Rc<RefCell<PlayShellState>>) {
    let (denied, pending) = {
        let Ok(st) = state_rc.try_borrow() else {
            return;
        };
        (
            st.server_loopback_storage_denied,
            st.window.local_storage().ok().flatten().as_ref()
                .map(load_and_migrate_outbox).unwrap_or_default(),
        )
    };
    if pending.is_empty() {
        return;
    }
    if denied {
        promote_replay_and_outbox_to_browser_local_ring(state_rc, None, true);
        pump_after_app_mutation(state_rc);
        return;
    }
    for entry in pending {
        post_outbox_replay_entry(state_rc, entry);
    }
}

fn valid_autosave_size(state_rc: &Rc<RefCell<PlayShellState>>, len: usize) -> bool {
    if len > MAX_REPLAY_STORAGE_ITEM_BYTES {
        if let Ok(mut st) = state_rc.try_borrow_mut() {
            st.app.show_toast("回放超过 4 MiB，未自动保存");
        }
        false
    } else {
        len > 0
    }
}

fn upload_auto_replay(state_rc: &Rc<RefCell<PlayShellState>>, tag: String, bytes: Vec<u8>) {
    if !valid_autosave_size(state_rc, bytes.len()) {
        return;
    }
    let clean_tag = if tag.trim().is_empty() {
        String::from("local")
    } else {
        tag.trim().to_string()
    };
    let digest = fnv1a64_hex(&bytes);

    let denied = state_rc
        .try_borrow()
        .map(|st| st.server_loopback_storage_denied)
        .unwrap_or(false);
    if denied {
        promote_replay_and_outbox_to_browser_local_ring(
            state_rc,
            Some(BrowserLocalReplay {
                digest,
                tag: clean_tag,
                bytes,
            }),
            true,
        );
        return;
    }

    let entry = ReplayOutboxEntry {
        digest,
        tag: clean_tag,
        bytes,
    };
    enqueue_replay_or_keep_local(state_rc, &entry);
    post_outbox_replay_entry(state_rc, entry);
}

fn post_outbox_replay_entry(state_rc: &Rc<RefCell<PlayShellState>>, entry: ReplayOutboxEntry) {
    let window = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        if st.server_loopback_storage_denied {
            drop(st);
            promote_replay_and_outbox_to_browser_local_ring(
                state_rc,
                Some(BrowserLocalReplay {
                    digest: entry.digest,
                    tag: entry.tag,
                    bytes: entry.bytes,
                }),
                true,
            );
            return;
        }
        if !st.in_flight_replay_digests.insert(entry.digest.clone()) {
            return;
        }
        st.window.clone()
    };

    let clean_tag = if entry.tag.trim().is_empty() {
        "local"
    } else {
        entry.tag.trim()
    };
    let url = format!(
        "/api/replays/save?tag={}",
        percent_encode_component(clean_tag)
    );
    let u8_arr = js_sys::Uint8Array::from(entry.bytes.as_slice());
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_body(u8_arr.as_ref());

    let promise = window.fetch_with_str_and_init(&url, &init);
    let digest_ok = entry.digest.clone();
    let tag_ok = entry.tag;
    let bytes_ok = entry.bytes;
    let digest_err = entry.digest;

    spawn_promise_pair(
        state_rc,
        &promise,
        move |rc, resp_val| {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.in_flight_replay_digests.remove(&digest_ok);
            }
            let Ok(resp) = resp_val.dyn_into::<Response>() else {
                return;
            };
            let status = resp.status();
            if resp.ok() {
                if let Some(storage) = rc.try_borrow().ok().and_then(|st| st.window.local_storage().ok().flatten()) {
                    ack_replay_digest(&storage, &digest_ok);
                }
                fetch_single_catalog(&rc, "/api/replays", CatalogKind::Replays);
            } else if status == 400 {
                // Corrupt/invalid replay payload: remove only this digest so it never retries forever.
                if let Some(storage) = rc.try_borrow().ok().and_then(|st| st.window.local_storage().ok().flatten()) {
                    ack_replay_digest(&storage, &digest_ok);
                }
            } else if status == 403 {
                promote_replay_and_outbox_to_browser_local_ring(
                    &rc,
                    Some(BrowserLocalReplay {
                        digest: digest_ok.clone(),
                        tag: tag_ok.clone(),
                        bytes: bytes_ok.clone(),
                    }),
                    true,
                );
                pump_after_app_mutation(&rc);
            }
            // Other transient HTTP errors (5xx) stay in `tank_replay_outbox_v2` for future retry.
        },
        move |rc, _err| {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.in_flight_replay_digests.remove(&digest_err);
            }
            // Network errors stay in `tank_replay_outbox_v2` for next boot retry.
        },
    );
}

fn flush_partial_replay_on_page_unload(state_rc: &Rc<RefCell<PlayShellState>>) {
    let (window, denied, partial) = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        (
            st.window.clone(),
            st.server_loopback_storage_denied,
            st.app.flush_partial_replay_on_unload(),
        )
    };
    let Some((tag, bytes)) = partial else {
        return;
    };
    if !valid_autosave_size(state_rc, bytes.len()) {
        return;
    }

    let clean_tag = if tag.trim().is_empty() {
        "partial"
    } else {
        tag.trim()
    };
    let digest = fnv1a64_hex(&bytes);

    if denied {
        promote_replay_and_outbox_to_browser_local_ring(
            state_rc,
            Some(BrowserLocalReplay {
                digest,
                tag: clean_tag.to_string(),
                bytes,
            }),
            true,
        );
        return;
    }

    // Attempt to persist to `tank_replay_outbox_v2` BEFORE calling `navigator.sendBeacon`:
    // `sendBeacon` returning `true` only means queued by browser (NOT HTTP 200). If `sendBeacon`
    // succeeds on loopback, server deduplicates by digest; if it fails or hits 403 on non-loopback,
    // a committed outbox entry remains for retry. A quota failure is reported separately.
    let outbox_entry = ReplayOutboxEntry {
        digest,
        tag: clean_tag.to_string(),
        bytes: bytes.clone(),
    };
    enqueue_replay_or_keep_local(state_rc, &outbox_entry);

    let url = format!(
        "/api/replays/save?tag={}",
        percent_encode_component(clean_tag)
    );
    let u8_arr = js_sys::Uint8Array::from(bytes.as_slice());
    let nav = window.navigator();
    let sent_beacon = js_sys::Reflect::get(nav.as_ref(), &JsValue::from_str("sendBeacon"))
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| {
            f.call2(nav.as_ref(), &JsValue::from_str(&url), u8_arr.as_ref())
                .ok()
        })
        .and_then(|res| res.as_bool())
        .unwrap_or(false);

    if !sent_beacon {
        let init = RequestInit::new();
        init.set_method("POST");
        init.set_body(u8_arr.as_ref());
        let _ = js_sys::Reflect::set(
            init.as_ref(),
            &JsValue::from_str("keepalive"),
            &JsValue::TRUE,
        );
        let _ = window.fetch_with_str_and_init(&url, &init);
    }
}

fn fetch_replay_from_url(state_rc: &Rc<RefCell<PlayShellState>>, url: &str, title: String) {
    let clean_url = url.trim();
    if clean_url.is_empty() {
        return;
    }
    if let Some(raw_digest) = clean_url.strip_prefix(LOCAL_REPLAY_URL_PREFIX) {
        let digest = raw_digest.trim();
        let found_bytes = state_rc.try_borrow().ok().and_then(|st| {
            st.local_replay_ring
                .iter()
                .find(|r| r.digest.eq_ignore_ascii_case(digest))
                .map(|r| r.bytes.clone())
                .or_else(|| {
                    let storage = st.window.local_storage().ok().flatten()?;
                    let raw_ring = storage.get_item(STORAGE_LOCAL_REPLAYS_V1_KEY).ok().flatten()?;
                    parse_local_replay_ring_json(&raw_ring)
                        .into_iter()
                        .find(|r| r.digest.eq_ignore_ascii_case(digest))
                        .map(|r| r.bytes)
                })
        });
        if let Ok(mut st) = state_rc.try_borrow_mut() {
            match found_bytes {
                Some(bytes) => {
                    if let Err(err) = st.app.load_replay_bytes(&title, &bytes) {
                        st.app.show_toast(format!("回放加载失败：{err}"));
                    }
                }
                None => {
                    st.app.show_toast("本地浏览器回放不存在或已被清理");
                }
            }
        }
        return;
    }
    let window = {
        let Ok(st) = state_rc.try_borrow() else {
            return;
        };
        st.window.clone()
    };
    let promise = window.fetch_with_str(clean_url);
    spawn_promise_pair(
        state_rc,
        &promise,
        move |rc, resp_val| {
            let Ok(resp) = resp_val.dyn_into::<Response>() else {
                if let Ok(mut st) = rc.try_borrow_mut() {
                    st.app.show_toast("回放文件拉取失败");
                }
                return;
            };
            if !resp.ok() {
                if let Ok(mut st) = rc.try_borrow_mut() {
                    st.app
                        .show_toast(format!("回放文件拉取失败 (HTTP {})", resp.status()));
                }
                return;
            }
            let Ok(buf_promise) = resp.array_buffer() else {
                return;
            };
            let title_inner = title.clone();
            spawn_promise_pair(
                &rc,
                &buf_promise,
                move |rc2, buf_val| {
                    let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
                    if let Ok(mut st) = rc2.try_borrow_mut() {
                        if let Err(err) = st.app.load_replay_bytes(&title_inner, &bytes) {
                            st.app.show_toast(format!("回放加载失败：{err}"));
                        }
                    }
                    pump_after_app_mutation(&rc2);
                },
                |rc2, _err| {
                    if let Ok(mut st) = rc2.try_borrow_mut() {
                        st.app.show_toast("回放字节读取失败");
                    }
                },
            );
        },
        |rc, _err| {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.app.show_toast("无法连接服务器获取回放");
            }
        },
    );
}

fn valid_replay_file_size(n: f64) -> bool { n > 0.0 && n <= MAX_REPLAY_STORAGE_ITEM_BYTES as f64 }

// ============================================================================
// Side-card portraits: pick, crop, compress, decode and keep
// ============================================================================

const STORAGE_PORTRAIT_PREFIX: &str = "tank_portrait_v1_";
/// Largest file accepted from the picker before it is shrunk (phone photos are big).
const MAX_PORTRAIT_SOURCE_BYTES: f64 = 25.0 * 1024.0 * 1024.0;
/// Still pictures are compressed under this, inside the 32 KiB still-picture limit.
const PORTRAIT_TARGET_BYTES: usize = 30 * 1024;

fn open_portrait_picker(state_rc: &Rc<RefCell<PlayShellState>>, key: PortraitKey) {
    let (input, created) = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        st.portrait_pick_key = Some(key);
        if let Some(input) = st.portrait_input.clone() {
            (input, false)
        } else {
            let Some(input) = st
                .document
                .create_element("input")
                .ok()
                .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            input.set_type("file");
            input.set_accept("image/*");
            let _ = input.set_attribute("style", "display:none");
            if let Some(body) = st.document.body() {
                let _ = body.append_child(&input);
            }
            st.portrait_input = Some(input.clone());
            (input, true)
        }
    };
    if created {
        let st_rc = state_rc.clone();
        let input_cb = input.clone();
        let target: &EventTarget = input.as_ref();
        let _ = add_listener(target, "change", move |_event: Event| {
            let file = input_cb.files().and_then(|fl| fl.get(0));
            let key = st_rc.try_borrow_mut().ok().and_then(|mut st| st.portrait_pick_key.take());
            if let (Some(file), Some(key)) = (file, key) {
                if file.size() <= 0.0 || file.size() > MAX_PORTRAIT_SOURCE_BYTES {
                    if let Ok(mut st) = st_rc.try_borrow_mut() {
                        st.app.show_toast("图片为空或超过 25 MiB，换一张试试");
                    }
                    pump_after_app_mutation(&st_rc);
                    return;
                }
                if !pick_animated_portrait(&st_rc, &file, key) {
                    pick_still_portrait(&st_rc, file.as_ref(), key, false);
                }
            }
        });
    }
    input.set_value("");
    let el: &HtmlElement = input.as_ref();
    el.click();
}

/// A still picture from the picker: cropped, compressed and handed to the app.
/// `first_frame` says it stands in for a moving picture this browser cannot read.
fn pick_still_portrait(state_rc: &Rc<RefCell<PlayShellState>>, blob: &Blob, key: PortraitKey, first_frame: bool) {
    portrait_from_blob(state_rc, blob, move |rc, canvas, ctx| {
        let rgba = canvas_rgba(&ctx, PORTRAIT_H);
        let jpeg = compress_portrait(&canvas, PORTRAIT_TARGET_BYTES);
        if let Ok(mut st) = rc.try_borrow_mut() {
            match (jpeg, rgba) {
                (Some(jpeg), Some(rgba)) => {
                    st.app.portrait_picked(key, jpeg, PORTRAIT_W, PORTRAIT_H, rgba);
                    if first_frame {
                        st.app.show_toast("这个浏览器读不了动图，先用了第一帧");
                    }
                }
                _ => st.app.show_toast("这张图片读不出来，换一张试试"),
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Animated portraits. GIF, animated WebP and APNG files are read with the browser's
// ImageDecoder (called from Rust through Reflect; no hand-written JS). Up to
// MAX_PORTRAIT_FRAMES frames are taken evenly across the clip, each cropped like a
// still picture, stacked into one sheet and compressed into a single JPEG. Frames are
// halved until the file fits the network limit. Browsers without ImageDecoder get the
// first frame as a still picture.
// ---------------------------------------------------------------------------

/// Room for the TTAP header in front of the JPEG sheet.
const PORTRAIT_ANIM_HEADER_ROOM: usize = 10 + 2 * MAX_PORTRAIT_FRAMES;

fn js_get(target: &JsValue, name: &str) -> JsValue {
    js_sys::Reflect::get(target, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
}

fn js_call(target: &JsValue, name: &str, args: &[JsValue]) -> Option<JsValue> {
    let f = js_get(target, name).dyn_into::<js_sys::Function>().ok()?;
    let list = js_sys::Array::new();
    for a in args {
        list.push(a);
    }
    f.apply(target, &list).ok()
}

struct AnimPick {
    key: PortraitKey,
    decoder: JsValue,
    /// Source frame numbers still to read, in order.
    pending: Vec<u32>,
    /// Source frames per picked frame, to stretch each delay over the skipped ones.
    stride: f64,
    sheet: HtmlCanvasElement,
    ctx: web_sys::CanvasRenderingContext2d,
    delays_ms: Vec<u16>,
}

/// Starts reading a moving picture. Returns false when the file is not one this
/// browser can read as moving, so the caller takes the still path.
fn pick_animated_portrait(state_rc: &Rc<RefCell<PlayShellState>>, file: &web_sys::File, key: PortraitKey) -> bool {
    let kind = file.type_();
    if !matches!(kind.as_str(), "image/gif" | "image/webp" | "image/apng" | "image/png") {
        return false;
    }
    let Some(window) = state_rc.try_borrow().ok().map(|st| st.window.clone()) else {
        return false;
    };
    let Ok(ctor) = js_get(window.as_ref(), "ImageDecoder").dyn_into::<js_sys::Function>() else {
        // GIF and WebP are often animated: say so when only a still can be made.
        if kind != "image/png" {
            pick_still_portrait(state_rc, file.as_ref(), key, true);
            return true;
        }
        return false;
    };
    let Some(stream) = js_call(file.as_ref(), "stream", &[]) else {
        return false;
    };
    let init = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&init, &"data".into(), &stream);
    let _ = js_sys::Reflect::set(&init, &"type".into(), &JsValue::from_str(&kind));
    let args = js_sys::Array::of1(&init);
    let Ok(decoder) = js_sys::Reflect::construct(&ctor, &args) else {
        return false;
    };
    let Ok(ready) = js_get(&js_get(&decoder, "tracks"), "ready").dyn_into::<js_sys::Promise>() else {
        let _ = js_call(&decoder, "close", &[]);
        return false;
    };
    let blob: Blob = file.clone().into();
    let fallback = blob.clone();
    spawn_promise_pair(
        state_rc,
        &ready,
        move |rc, _| {
            let track = js_get(&js_get(&decoder, "tracks"), "selectedTrack");
            let count = js_get(&track, "frameCount").as_f64().unwrap_or(0.0);
            if count.is_nan() || count < 2.0 {
                let _ = js_call(&decoder, "close", &[]);
                pick_still_portrait(&rc, &blob, key, false);
                return;
            }
            let count = count.min(10_000.0) as u32;
            let n = count.min(MAX_PORTRAIT_FRAMES as u32);
            let pending: Vec<u32> = (0..n).map(|i| (u64::from(i) * u64::from(count) / u64::from(n)) as u32).collect();
            let made = rc.try_borrow().ok().and_then(|st| {
                let canvas = st.document.create_element("canvas").ok()?.dyn_into::<HtmlCanvasElement>().ok()?;
                canvas.set_width(PORTRAIT_W);
                canvas.set_height(PORTRAIT_H * n);
                let ctx = canvas.get_context("2d").ok()??.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()?;
                Some((canvas, ctx))
            });
            let Some((sheet, ctx)) = made else {
                let _ = js_call(&decoder, "close", &[]);
                return;
            };
            ctx.set_fill_style_str("#f5f6f8");
            ctx.fill_rect(0.0, 0.0, f64::from(PORTRAIT_W), f64::from(PORTRAIT_H * n));
            ctx.set_image_smoothing_enabled(true);
            let pick = AnimPick {
                key,
                decoder: decoder.clone(),
                pending: pending.into_iter().rev().collect(),
                stride: f64::from(count) / f64::from(n),
                sheet,
                ctx,
                delays_ms: Vec::new(),
            };
            read_next_portrait_frame(&rc, Rc::new(RefCell::new(pick)));
        },
        move |rc, _| pick_still_portrait(&rc, &fallback, key, false),
    );
    true
}

fn read_next_portrait_frame(state_rc: &Rc<RefCell<PlayShellState>>, pick: Rc<RefCell<AnimPick>>) {
    let Some(index) = pick.borrow_mut().pending.pop() else {
        finish_animated_portrait(state_rc, &pick.borrow());
        return;
    };
    let opts = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&opts, &"frameIndex".into(), &JsValue::from(index));
    let decoder = pick.borrow().decoder.clone();
    let Some(promise) = js_call(&decoder, "decode", &[opts.into()]).and_then(|p| p.dyn_into::<js_sys::Promise>().ok()) else {
        let _ = js_call(&decoder, "close", &[]);
        return;
    };
    let on_err = pick.clone();
    spawn_promise_pair(
        state_rc,
        &promise,
        move |rc, result| {
            let frame = js_get(&result, "image");
            {
                let mut p = pick.borrow_mut();
                let row = p.delays_ms.len() as f64;
                let sw = js_get(&frame, "displayWidth").as_f64().unwrap_or(0.0);
                let sh = js_get(&frame, "displayHeight").as_f64().unwrap_or(0.0);
                let (w, h) = (f64::from(PORTRAIT_W), f64::from(PORTRAIT_H));
                if sw > 0.0 && sh > 0.0 {
                    let scale = (w / sw).max(h / sh);
                    let (cw, ch) = (w / scale, h / scale);
                    let args = [
                        frame.clone(),
                        JsValue::from((sw - cw) * 0.5),
                        JsValue::from((sh - ch) * 0.5),
                        JsValue::from(cw),
                        JsValue::from(ch),
                        JsValue::from(0.0),
                        JsValue::from(row * h),
                        JsValue::from(w),
                        JsValue::from(h),
                    ];
                    let _ = js_call(p.ctx.as_ref(), "drawImage", &args);
                }
                // VideoFrame.duration is in microseconds and may be missing.
                let us = js_get(&frame, "duration").as_f64().filter(|d| d.is_finite() && *d > 0.0).unwrap_or(100_000.0);
                let ms = (us / 1000.0 * p.stride).round();
                let ms = ms.clamp(f64::from(*PORTRAIT_FRAME_MS.start()), f64::from(*PORTRAIT_FRAME_MS.end())) as u16;
                p.delays_ms.push(ms);
            }
            let _ = js_call(&frame, "close", &[]);
            read_next_portrait_frame(&rc, pick.clone());
        },
        move |rc, _| {
            let _ = js_call(&on_err.borrow().decoder, "close", &[]);
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.app.show_toast("这张动图读不出来，换一张试试");
            }
            pump_after_app_mutation(&rc);
        },
    );
}

/// Compresses the sheet, halving the frames until it fits, and hands it to the app.
fn finish_animated_portrait(state_rc: &Rc<RefCell<PlayShellState>>, pick: &AnimPick) {
    let _ = js_call(&pick.decoder, "close", &[]);
    let mut sheet = pick.sheet.clone();
    let mut ctx = pick.ctx.clone();
    let mut delays = pick.delays_ms.clone();
    let budget = MAX_PORTRAIT_BYTES - PORTRAIT_ANIM_HEADER_ROOM;
    let result = loop {
        let frames = delays.len() as u32;
        let target = if frames >= 2 { budget } else { PORTRAIT_TARGET_BYTES };
        if let Some(jpeg) = compress_portrait(&sheet, target) {
            let file = if frames >= 2 { encode_animated_portrait(PORTRAIT_W as u16, PORTRAIT_H as u16, &delays, &jpeg) } else { Some(jpeg) };
            break file.zip(canvas_rgba(&ctx, PORTRAIT_H * frames.max(1))).map(|(f, rgba)| (f, frames.max(1), rgba));
        }
        if frames < 2 {
            break None;
        }
        // Keep every other frame; each kept frame also covers the one dropped after it.
        let kept = frames.div_ceil(2);
        let made = state_rc.try_borrow().ok().and_then(|st| {
            let canvas = st.document.create_element("canvas").ok()?.dyn_into::<HtmlCanvasElement>().ok()?;
            canvas.set_width(PORTRAIT_W);
            canvas.set_height(PORTRAIT_H * kept);
            let c = canvas.get_context("2d").ok()??.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()?;
            Some((canvas, c))
        });
        let Some((next, next_ctx)) = made else {
            break None;
        };
        let (w, h) = (f64::from(PORTRAIT_W), f64::from(PORTRAIT_H));
        let mut merged = Vec::with_capacity(kept as usize);
        for k in 0..kept {
            let src = f64::from(k * 2) * h;
            let _ = next_ctx.draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                &sheet, 0.0, src, w, h, 0.0, f64::from(k) * h, w, h);
            let pair: u32 = delays.iter().skip(k as usize * 2).take(2).map(|&d| u32::from(d)).sum();
            merged.push(pair.min(u32::from(*PORTRAIT_FRAME_MS.end())) as u16);
        }
        sheet = next;
        ctx = next_ctx;
        delays = merged;
        if delays.len() < 2 {
            // A single frame left: keep it as a still picture.
            delays.clear();
        }
    };
    if let Ok(mut st) = state_rc.try_borrow_mut() {
        match result {
            Some((file, frames, rgba)) => st.app.portrait_picked(pick.key, file, PORTRAIT_W, PORTRAIT_H * frames, rgba),
            None => st.app.show_toast("这张动图压缩后仍太大，换一张短一点的试试"),
        }
    }
    pump_after_app_mutation(state_rc);
}

/// Draws an image file into an upright PORTRAIT_W × PORTRAIT_H canvas, cropped to fill
/// it, then calls `done`. Unreadable files end with a toast.
fn portrait_from_blob<F>(state_rc: &Rc<RefCell<PlayShellState>>, blob: &Blob, done: F)
where
    F: FnOnce(Rc<RefCell<PlayShellState>>, HtmlCanvasElement, web_sys::CanvasRenderingContext2d) + 'static,
{
    let Some(window) = state_rc.try_borrow().ok().map(|st| st.window.clone()) else {
        return;
    };
    let Ok(promise) = window.create_image_bitmap_with_blob(blob) else {
        return;
    };
    let mut done = Some(done);
    spawn_promise_pair(
        state_rc,
        &promise,
        move |rc, val| {
            let Ok(bitmap) = val.dyn_into::<web_sys::ImageBitmap>() else {
                return;
            };
            let made = rc.try_borrow().ok().and_then(|st| {
                let canvas = st.document.create_element("canvas").ok()?.dyn_into::<HtmlCanvasElement>().ok()?;
                canvas.set_width(PORTRAIT_W);
                canvas.set_height(PORTRAIT_H);
                let ctx = canvas.get_context("2d").ok()??.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()?;
                Some((canvas, ctx))
            });
            let (sw, sh) = (f64::from(bitmap.width()), f64::from(bitmap.height()));
            if let (Some((canvas, ctx)), true) = (made, sw > 0.0 && sh > 0.0) {
                let (w, h) = (f64::from(PORTRAIT_W), f64::from(PORTRAIT_H));
                // Light card colour behind transparent pictures; JPEG keeps no alpha.
                ctx.set_fill_style_str("#f5f6f8");
                ctx.fill_rect(0.0, 0.0, w, h);
                ctx.set_image_smoothing_enabled(true);
                let scale = (w / sw).max(h / sh);
                let (cw, ch) = (w / scale, h / scale);
                let _ = ctx.draw_image_with_image_bitmap_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                    &bitmap, (sw - cw) * 0.5, (sh - ch) * 0.5, cw, ch, 0.0, 0.0, w, h);
                bitmap.close();
                if let Some(f) = done.take() {
                    f(rc.clone(), canvas, ctx);
                }
            } else {
                bitmap.close();
            }
            pump_after_app_mutation(&rc);
        },
        |rc, _err| {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.app.show_toast("这张图片读不出来，换一张试试");
            }
            pump_after_app_mutation(&rc);
        },
    );
}

fn canvas_rgba(ctx: &web_sys::CanvasRenderingContext2d, height: u32) -> Option<Vec<u8>> {
    let data = ctx
        .get_image_data(0.0, 0.0, f64::from(PORTRAIT_W), f64::from(height))
        .ok()?;
    Some(data.data().0)
}

/// JPEG bytes of the canvas, lowering the quality until it fits `target` bytes.
fn compress_portrait(canvas: &HtmlCanvasElement, target: usize) -> Option<Vec<u8>> {
    let target_bytes = target;
    for q in [0.85, 0.72, 0.6, 0.45, 0.3] {
        let url = canvas
            .to_data_url_with_type_and_encoder_options("image/jpeg", &JsValue::from_f64(q))
            .ok()?;
        let b64 = url.split_once(";base64,")?.1;
        let bytes = decode_base64(b64)?;
        if bytes.len() <= target_bytes {
            return Some(bytes);
        }
    }
    None
}

fn decode_portrait_bytes(state_rc: &Rc<RefCell<PlayShellState>>, key: PortraitKey, generation: u32, bytes: &[u8]) {
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes));
    let Ok(blob) = Blob::new_with_u8_array_sequence(&parts) else {
        return;
    };
    let Some(window) = state_rc.try_borrow().ok().map(|st| st.window.clone()) else {
        return;
    };
    let Ok(promise) = window.create_image_bitmap_with_blob(&blob) else {
        return;
    };
    spawn_promise_pair(
        state_rc,
        &promise,
        move |rc, val| {
            let Ok(bitmap) = val.dyn_into::<web_sys::ImageBitmap>() else {
                return;
            };
            let (bw, bh) = (bitmap.width(), bitmap.height());
            // A frame sheet is exactly one frame wide and a whole number of frames high;
            // anything else is cropped to one upright frame like a picked picture.
            let frames = if bw == PORTRAIT_W && bh % PORTRAIT_H == 0 { (bh / PORTRAIT_H).clamp(1, MAX_PORTRAIT_FRAMES as u32) } else { 1 };
            let height = PORTRAIT_H * frames;
            let made = rc.try_borrow().ok().and_then(|st| {
                let canvas = st.document.create_element("canvas").ok()?.dyn_into::<HtmlCanvasElement>().ok()?;
                canvas.set_width(PORTRAIT_W);
                canvas.set_height(height);
                let ctx = canvas.get_context("2d").ok()??.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()?;
                Some(ctx)
            });
            if let (Some(ctx), true) = (made, bw > 0 && bh > 0) {
                let (w, h) = (f64::from(PORTRAIT_W), f64::from(height));
                let (sw, sh) = (f64::from(bw), f64::from(bh));
                ctx.set_fill_style_str("#f5f6f8");
                ctx.fill_rect(0.0, 0.0, w, h);
                let scale = (w / sw).max(h / sh);
                let (cw, ch) = (w / scale, h / scale);
                let _ = ctx.draw_image_with_image_bitmap_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                    &bitmap, (sw - cw) * 0.5, (sh - ch) * 0.5, cw, ch, 0.0, 0.0, w, h);
                if let (Some(rgba), Ok(mut st)) = (canvas_rgba(&ctx, height), rc.try_borrow_mut()) {
                    st.app.portrait_decoded(key, generation, PORTRAIT_W, height, rgba);
                }
            }
            bitmap.close();
            pump_after_app_mutation(&rc);
        },
        |_rc, _err| {},
    );
}

fn save_portrait(state_rc: &Rc<RefCell<PlayShellState>>, seat: u8, bytes: &[u8]) {
    let post = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        let key = format!("{STORAGE_PORTRAIT_PREFIX}{seat}");
        let saved = st.window.local_storage().ok().flatten().is_some_and(|storage| {
            if bytes.is_empty() {
                storage.remove_item(&key).is_ok()
            } else {
                storage.set_item(&key, &encode_base64(bytes)).is_ok()
            }
        });
        if !saved && st.server_loopback_storage_denied {
            st.app.show_toast("浏览器未能保存立绘；本局仍显示，关闭页面后会丢失");
        }
        (!st.server_loopback_storage_denied).then(|| st.window.clone())
    };
    let Some(window) = post else {
        return;
    };
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_body(&js_sys::Uint8Array::from(bytes));
    let promise = window.fetch_with_str_and_init(&format!("/api/portraits/{seat}"), &init);
    let failed = |rc: Rc<RefCell<PlayShellState>>| {
        if let Ok(mut st) = rc.try_borrow_mut() {
            st.app.show_toast(PORTRAIT_SERVER_SAVE_FAILED);
        }
        pump_after_app_mutation(&rc);
    };
    spawn_promise_pair(
        state_rc,
        &promise,
        move |rc, resp_val| {
            if !resp_val.dyn_into::<Response>().is_ok_and(|resp| resp.ok()) {
                failed(rc);
            }
        },
        move |rc, _e| failed(rc),
    );
}

const PORTRAIT_SERVER_SAVE_FAILED: &str = "立绘没能存到本机服务器；这个浏览器里仍保留";

/// Which seats still need the local server's copy after this browser's own copies are
/// loaded: every seat without one, so one saved seat never hides the rest.
fn portrait_seats_from_server(local_found: u16) -> impl Iterator<Item = u8> {
    (0..PORTRAIT_SEATS as u8).filter(move |seat| local_found & (1 << seat) == 0)
}

/// Saved portraits: this browser's copy first, then the local server's (the desktop
/// app opens on a new port each time, so its browser storage does not last).
fn restore_saved_portraits(state_rc: &Rc<RefCell<PlayShellState>>) {
    let (found, fetch) = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        let mut found: u16 = 0;
        if let Ok(Some(storage)) = st.window.local_storage() {
            for seat in 0..PORTRAIT_SEATS as u8 {
                let saved = storage
                    .get_item(&format!("{STORAGE_PORTRAIT_PREFIX}{seat}"))
                    .ok()
                    .flatten()
                    .and_then(|b64| decode_base64(&b64));
                if let Some(bytes) = saved {
                    st.app.load_saved_portrait(seat, &bytes);
                    found |= 1 << seat;
                }
            }
        }
        let fetch = (!st.server_loopback_storage_denied && st.is_loopback_origin).then(|| st.window.clone());
        (found, fetch)
    };
    if found != 0 {
        pump_after_app_mutation(state_rc);
    }
    let Some(window) = fetch else {
        return;
    };
    if portrait_seats_from_server(found).next().is_none() {
        return;
    }
    let promise = window.fetch_with_str("/api/portraits");
    spawn_promise_pair(
        state_rc,
        &promise,
        move |rc, resp_val| {
            let Ok(resp) = resp_val.dyn_into::<Response>() else {
                return;
            };
            if !resp.ok() {
                return;
            }
            let Ok(text_promise) = resp.text() else {
                return;
            };
            spawn_promise_pair(
                &rc,
                &text_promise,
                move |rc2, text_val| {
                    let Some(text) = text_val.as_string() else {
                        return;
                    };
                    let obj = js_sys::JSON::parse(&text).ok().and_then(|v| v.dyn_into::<js_sys::Object>().ok());
                    let Some(obj) = obj else {
                        return;
                    };
                    if let Ok(mut st) = rc2.try_borrow_mut() {
                        for seat in portrait_seats_from_server(found) {
                            let val = js_sys::Reflect::get(&obj, &JsValue::from_str(&seat.to_string())).ok();
                            let bytes = val.and_then(|v| v.as_string()).and_then(|b64| decode_base64(&b64));
                            if let Some(bytes) = bytes {
                                if let Ok(Some(storage)) = st.window.local_storage() {
                                    let _ = storage.set_item(&format!("{STORAGE_PORTRAIT_PREFIX}{seat}"), &encode_base64(&bytes));
                                }
                                st.app.load_saved_portrait(seat, &bytes);
                            }
                        }
                    }
                    pump_after_app_mutation(&rc2);
                },
                |_rc2, _e| {},
            );
        },
        |_rc, _e| {},
    );
}

fn read_replay_file_blob(state_rc: &Rc<RefCell<PlayShellState>>, file: File) {
    if !valid_replay_file_size(file.size()) {
        if let Ok(mut st) = state_rc.try_borrow_mut() { st.app.show_toast("回放文件为空或超过 4 MiB，未读取"); }
        pump_after_app_mutation(state_rc);
        return;
    }
    let title = file.name();
    let Ok(reader) = FileReader::new() else {
        return;
    };
    let cb_id = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        st.alloc_cb_id()
    };

    let reader_for_cb = reader.clone();
    let weak = Rc::downgrade(state_rc);
    let on_load_end = Closure::<dyn FnMut(Event)>::own_assert_unwind_safe(move |_ev: Event| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        if let Ok(res_val) = reader_for_cb.result() {
            if res_val.is_instance_of::<js_sys::ArrayBuffer>() {
                let bytes = js_sys::Uint8Array::new(&res_val).to_vec();
                if let Ok(mut st) = rc.try_borrow_mut() {
                    if let Err(err) = st.app.load_replay_bytes(&title, &bytes) {
                        st.app.show_toast(format!("回放导入失败：{err}"));
                    }
                }
            } else if let Ok(mut st) = rc.try_borrow_mut() {
                st.app.show_toast("回放文件读取为空");
            }
        }
        if let Ok(mut st) = rc.try_borrow_mut() {
            st.retire_ev_cb(cb_id);
        }
        pump_after_app_mutation(&rc);
    });

    let opts = AddEventListenerOptions::new();
    opts.set_once(true);
    let reader_target: &EventTarget = reader.as_ref();
    let _ = reader_target.add_event_listener_with_callback_and_add_event_listener_options(
        "loadend",
        on_load_end.as_js_value().unchecked_ref(),
        &opts,
    );

    if reader.read_as_array_buffer(&file).is_ok() {
        if let Ok(mut st) = state_rc.try_borrow_mut() {
            st.in_flight_ev_closures.insert(cb_id, on_load_end);
        }
    }
}

fn download_replay_blob(state_rc: &Rc<RefCell<PlayShellState>>, filename: &str, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let document = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        if let Some(prev_url) = st.last_download_blob_url.take() {
            let _ = Url::revoke_object_url(&prev_url);
        }
        st.document.clone()
    };

    let u8_arr = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::of1(u8_arr.as_ref());
    let bag = BlobPropertyBag::new();
    bag.set_type("application/octet-stream");
    let Ok(blob) = Blob::new_with_u8_array_sequence_and_options(parts.as_ref(), &bag) else {
        return;
    };
    let Ok(obj_url) = Url::create_object_url_with_blob(&blob) else {
        return;
    };

    if let Ok(el) = document.create_element("a") {
        if let Ok(anchor) = el.dyn_into::<HtmlAnchorElement>() {
            let clean_name = if filename.trim().is_empty() {
                "match.ttrep"
            } else {
                filename.trim()
            };
            anchor.set_href(&obj_url);
            anchor.set_download(clean_name);
            anchor.style().set_css_text("display:none");
            let anchor_el: &Element = anchor.as_ref();
            if let Some(body) = document.body() {
                let _ = body.insert_adjacent_element("beforeend", anchor_el);
            }
            let anchor_html: &HtmlElement = anchor.as_ref();
            anchor_html.click();
            anchor_el.remove();
        }
    }

    if let Ok(mut st) = state_rc.try_borrow_mut() {
        st.last_download_blob_url = Some(obj_url);
    }
}

fn select_skin_pack(state_rc: &Rc<RefCell<PlayShellState>>, id: &str, base_url: &str) {
    let clean_id = id.trim();
    let is_default = clean_id.is_empty()
        || clean_id.eq_ignore_ascii_case(DEFAULT_SKIN_PACK_ID)
        || clean_id.eq_ignore_ascii_case("default");

    let custom_job = {
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        st.skin_pack_generation = st.skin_pack_generation.wrapping_add(1);
        let gen = st.skin_pack_generation;

        if is_default {
            st.pending_custom_skin = None;
            st.active_skin_pack_id = String::from(DEFAULT_SKIN_PACK_ID);
            if let Some(def_pack) = st.default_skin_pack.clone() {
                st.painter.clear_sprites();
                st.painter.clear_cached_layers();
                match st.default_skin.clone() {
                    Some(skin) => st.app.set_skin(Some(skin)),
                    None => st.app.set_skin_pack(Some(&def_pack)),
                }
                st.skin_loaded = true;
                st.skin_files_loaded = def_pack.files.len() as u32;
            }
            None
        } else {
            let resolved_base = if base_url.trim().is_empty() {
                format!("/mods/skins/{}", percent_encode_component(clean_id))
            } else {
                base_url.trim().trim_end_matches('/').to_string()
            };
            if let Some(def_pack) = st.default_skin_pack.clone() {
                st.pending_custom_skin = None;
                Some((
                    st.window.clone(),
                    clean_id.to_string(),
                    resolved_base,
                    def_pack,
                    gen,
                ))
            } else {
                // Initial 75-texture built-in load hasn't finished yet; queue overlay until ready.
                st.pending_custom_skin = Some((clean_id.to_string(), resolved_base));
                None
            }
        }
    };

    if let Some((window, pack_id, resolved_base, base_pack, gen)) = custom_job {
        start_custom_skin_overlay_load(state_rc, window, pack_id, resolved_base, base_pack, gen);
    }
}

struct CustomSkinAccumulator {
    merged: RawAssetPack,
    total: usize,
    completed: usize,
    overlaid: usize,
}

fn start_custom_skin_overlay_load(
    state_rc: &Rc<RefCell<PlayShellState>>,
    window: Window,
    pack_id: String,
    base_url: String,
    base_pack: RawAssetPack,
    gen: u64,
) {
    let paths = default_4399_skin_paths();
    if paths.is_empty() {
        return;
    }

    let acc = Rc::new(RefCell::new(CustomSkinAccumulator {
        merged: base_pack,
        total: paths.len(),
        completed: 0,
        overlaid: 0,
    }));

    for &rel_path in paths {
        let url = format!("{base_url}/{rel_path}");
        let promise = window.fetch_with_str(&url);
        let acc_ok = acc.clone();
        let pack_id_ok = pack_id.clone();
        let acc_err = acc.clone();
        let pack_id_err = pack_id.clone();

        spawn_promise_pair(
            state_rc,
            &promise,
            move |rc, resp_val| {
                let Ok(resp) = resp_val.dyn_into::<Response>() else {
                    finish_one_custom_skin(&rc, &acc_ok, &pack_id_ok, gen, None);
                    return;
                };
                if !resp.ok() {
                    finish_one_custom_skin(&rc, &acc_ok, &pack_id_ok, gen, None);
                    return;
                }
                let Ok(buf_promise) = resp.array_buffer() else {
                    finish_one_custom_skin(&rc, &acc_ok, &pack_id_ok, gen, None);
                    return;
                };
                let acc_buf = acc_ok.clone();
                let pack_id_buf = pack_id_ok.clone();
                let acc_buf_err = acc_ok.clone();
                let pack_id_buf_err = pack_id_ok.clone();
                spawn_promise_pair(
                    &rc,
                    &buf_promise,
                    move |rc2, buf_val| {
                        let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
                        finish_one_custom_skin(
                            &rc2,
                            &acc_buf,
                            &pack_id_buf,
                            gen,
                            Some((rel_path, bytes)),
                        );
                    },
                    move |rc2, _err| {
                        finish_one_custom_skin(&rc2, &acc_buf_err, &pack_id_buf_err, gen, None);
                    },
                );
            },
            move |rc, _err| {
                finish_one_custom_skin(&rc, &acc_err, &pack_id_err, gen, None);
            },
        );
    }
}

fn finish_one_custom_skin(
    state_rc: &Rc<RefCell<PlayShellState>>,
    acc_rc: &Rc<RefCell<CustomSkinAccumulator>>,
    pack_id: &str,
    gen: u64,
    loaded: Option<(&'static str, Vec<u8>)>,
) {
    let finished_pack = {
        let Ok(mut acc) = acc_rc.try_borrow_mut() else {
            return;
        };
        if let Some((rel_path, bytes)) = loaded {
            if !bytes.is_empty() {
                acc.merged.insert(rel_path, bytes);
                acc.overlaid += 1;
            }
        }
        acc.completed += 1;
        if acc.completed >= acc.total {
            Some((acc.merged.clone(), acc.overlaid))
        } else {
            None
        }
    };

    if let Some((merged, overlaid)) = finished_pack {
        let mut applied = false;
        if let Ok(mut st) = state_rc.try_borrow_mut() {
            if st.skin_pack_generation == gen {
                st.painter.clear_sprites();
                st.painter.clear_cached_layers();
                st.app.set_skin_pack(Some(&merged));
                st.active_skin_pack_id = pack_id.to_string();
                st.skin_loaded = true;
                st.skin_files_loaded = merged.files.len() as u32;
                if overlaid > 0 {
                    st.app
                        .show_toast(format!("已切换皮肤包：{pack_id}（覆盖 {overlaid} 张贴图）"));
                } else {
                    st.app
                        .show_toast(format!("皮肤包 {pack_id} 未找到自定义贴图，已保留原版外观"));
                }
                applied = true;
            }
        }
        if applied {
            pump_after_app_mutation(state_rc);
        }
    }
}

fn is_ime_or_text_input_event(event: &KeyboardEvent) -> bool {
    if event.is_composing() || event.key_code() == 229 {
        return true;
    }
    if let Some(target) = event.target() {
        if target.is_instance_of::<HtmlInputElement>()
            || target.is_instance_of::<HtmlTextAreaElement>()
        {
            return true;
        }
    }
    false
}

fn add_listener<E, F>(target: &EventTarget, event_name: &str, mut handler: F) -> Result<(), JsValue>
where
    E: JsCast + 'static,
    F: FnMut(E) + 'static,
{
    let closure = Closure::<dyn FnMut(Event)>::own_assert_unwind_safe(move |raw_ev: Event| {
        if let Ok(typed_ev) = raw_ev.dyn_into::<E>() {
            handler(typed_ev);
        }
    });
    target.add_event_listener_with_callback(
        event_name,
        closure.as_js_value().unchecked_ref::<js_sys::Function>(),
    )?;
    closure.forget();
    Ok(())
}

fn install_dom_listeners(
    window: &Window,
    document: &Document,
    canvas: &HtmlCanvasElement,
    state: &Rc<RefCell<PlayShellState>>,
    raf_fn: &Rc<OnceCell<js_sys::Function>>,
) -> Result<(), JsValue> {
    let win_target: &EventTarget = window.as_ref();
    let doc_target: &EventTarget = document.as_ref();
    let canvas_target: &EventTarget = canvas.as_ref();

    // Keydown: unlock audio, skip IME composition / text input focus and browser modifier combos.
    {
        let st_rc = state.clone();
        add_listener(win_target, "keydown", move |event: KeyboardEvent| {
            let mixer_opt = st_rc.try_borrow().ok().map(|st| st.mixer.clone());
            if let Some(ref mixer) = mixer_opt {
                crate::WebAudioMixer::unlock_or_resume(mixer);
            }
            if is_ime_or_text_input_event(&event) {
                return;
            }
            if st_rc
                .try_borrow()
                .map(|st| st.app.has_active_text_field())
                .unwrap_or(false)
            {
                return;
            }
            if event.ctrl_key() || event.meta_key() || event.alt_key() {
                return;
            }
            let mut mutated = false;
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let handled = st.app.on_key_event(&event.code(), true);
                if handled {
                    event.prevent_default();
                }
                mutated = true;
            }
            if mutated {
                pump_after_app_mutation(&st_rc);
            }
        })?;
    }

    // Keyup: release held keys cleanly while skipping active IME composition / text inputs.
    {
        let st_rc = state.clone();
        add_listener(win_target, "keyup", move |event: KeyboardEvent| {
            if is_ime_or_text_input_event(&event) {
                return;
            }
            if st_rc
                .try_borrow()
                .map(|st| st.app.has_active_text_field())
                .unwrap_or(false)
            {
                return;
            }
            let mut mutated = false;
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let handled = st.app.on_key_event(&event.code(), false);
                if handled && !event.ctrl_key() && !event.meta_key() && !event.alt_key() {
                    event.prevent_default();
                }
                mutated = true;
            }
            if mutated {
                pump_after_app_mutation(&st_rc);
            }
        })?;
    }

    // Window focus: re-activate keyboard state and auto-resume suspended/interrupted Web Audio.
    {
        let st_rc = state.clone();
        add_listener(win_target, "focus", move |_event: Event| {
            let mixer_opt = if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.app.on_focus_or_visible();
                Some(st.mixer.clone())
            } else {
                None
            };
            if let Some(ref mixer) = mixer_opt {
                crate::WebAudioMixer::unlock_or_resume(mixer);
            }
        })?;
    }

    // Window blur: clear latched inputs, stop looping motors, and reset rAF delta baseline.
    {
        let st_rc = state.clone();
        add_listener(win_target, "blur", move |_event: Event| {
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.handle_blur_or_hidden();
            }
        })?;
    }

    {
        let state = state.clone();
        add_listener(doc_target, "fullscreenchange", move |_event: Event| {
            display::sync_fullscreen(&state);
        })?;
    }

    // Resize / orientationchange / visualViewport resize: refresh safe-area insets & IME anchor.
    {
        let st_rc = state.clone();
        add_listener(win_target, "resize", move |_event: Event| {
            display::release_soft_on_natural_landscape(&st_rc);
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.refresh_safe_area_insets();
                st.ime_last_rect_bits = None;
            }
            pump_after_app_mutation(&st_rc);
        })?;
    }
    {
        let st_rc = state.clone();
        add_listener(win_target, "orientationchange", move |_event: Event| {
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.refresh_safe_area_insets();
                st.ime_last_rect_bits = None;
            }
            pump_after_app_mutation(&st_rc);
        })?;
    }
    if let Some(vv) = window.visual_viewport() {
        let vv_target: &EventTarget = vv.as_ref();
        let st_rc = state.clone();
        add_listener(vv_target, "resize", move |_event: Event| {
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.refresh_safe_area_insets();
                st.ime_last_rect_bits = None;
            }
            pump_after_app_mutation(&st_rc);
        })?;
    }

    // Document visibilitychange: stop rAF loop when hidden (ROADMAP #6), resume audio + rAF on return.
    {
        let st_rc = state.clone();
        let win_vis = window.clone();
        let doc_vis = document.clone();
        let raf_vis = raf_fn.clone();
        add_listener(doc_target, "visibilitychange", move |_event: Event| {
            if doc_vis.hidden() {
                let pending_id = if let Ok(mut st) = st_rc.try_borrow_mut() {
                    st.handle_blur_or_hidden();
                    st.raf_handle.take()
                } else {
                    None
                };
                if let Some(id) = pending_id {
                    let _ = win_vis.cancel_animation_frame(id);
                }
            } else {
                let mixer_opt = if let Ok(mut st) = st_rc.try_borrow_mut() {
                    st.last_render_ms = None;
                    st.app.on_focus_or_visible();
                    st.refresh_safe_area_insets();
                    Some(st.mixer.clone())
                } else {
                    None
                };
                if let Some(ref mixer) = mixer_opt {
                    crate::WebAudioMixer::unlock_or_resume(mixer);
                }
                schedule_next_raf(&win_vis, &doc_vis, &st_rc, &raf_vis);
            }
        })?;
    }

    // Page unload (`pagehide` + `beforeunload`): flush partial match replay via `sendBeacon`.
    {
        let st_rc = state.clone();
        add_listener(win_target, "pagehide", move |_event: Event| {
            flush_partial_replay_on_page_unload(&st_rc);
        })?;
    }
    {
        let st_rc = state.clone();
        add_listener(win_target, "beforeunload", move |_event: Event| {
            flush_partial_replay_on_page_unload(&st_rc);
        })?;
    }

    // Canvas `touchstart`: ensures older iOS Safari WebKit unlocks WebAudio on first finger touch.
    {
        let st_rc = state.clone();
        add_listener(canvas_target, "touchstart", move |_event: Event| {
            let mixer_opt = st_rc.try_borrow().ok().map(|st| st.mixer.clone());
            if let Some(ref mixer) = mixer_opt {
                crate::WebAudioMixer::unlock_or_resume(mixer);
            }
        })?;
    }

    // Multi-touch PointerEvents (`pointerdown` / `pointermove` / `pointerup` / `pointercancel`).
    {
        let st_rc = state.clone();
        let canvas_pd = canvas.clone();
        add_listener(canvas_target, "pointerdown", move |event: PointerEvent| {
            let ptype = event.pointer_type();
            if ptype == "mouse" {
                return;
            }
            let mixer_opt = st_rc.try_borrow().ok().map(|st| st.mixer.clone());
            if let Some(ref mixer) = mixer_opt {
                crate::WebAudioMixer::unlock_or_resume(mixer);
            }
            let pid = event.pointer_id();
            let canvas_el: &Element = canvas_pd.as_ref();
            let _ = canvas_el.set_pointer_capture(pid);

            let client_x = event.client_x() as f32;
            let client_y = event.client_y() as f32;
            let mut mutated = false;
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.app.set_coarse_pointer_device(true);
                let (raw_w, raw_h) = st.raw_window_css_size();
                let vp = st.compute_current_viewport();
                st.last_viewport = vp;
                let consumed =
                    st.app
                        .on_touch_pointer_down(pid, client_x, client_y, raw_w, raw_h, vp);
                if !consumed {
                    let (lx, ly, inside) = st.map_client_point(client_x, client_y);
                    st.ui_fallback_touch_id = Some(pid);
                    st.app.on_touch_ui_move(lx, ly, inside, vp);
                    st.app.on_touch_ui_down(lx, ly, vp);
                }
                mutated = true;
            }
            if mutated {
                pump_after_app_mutation(&st_rc);
                event.prevent_default();
            }
        })?;
    }
    {
        let st_rc = state.clone();
        add_listener(canvas_target, "pointermove", move |event: PointerEvent| {
            if event.pointer_type() == "mouse" {
                return;
            }
            let pid = event.pointer_id();
            let client_x = event.client_x() as f32;
            let client_y = event.client_y() as f32;
            let mut mutated = false;
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let (raw_w, raw_h) = st.raw_window_css_size();
                let vp = st.compute_current_viewport();
                st.last_viewport = vp;
                let consumed =
                    st.app
                        .on_touch_pointer_move(pid, client_x, client_y, raw_w, raw_h, vp);
                if !consumed && st.ui_fallback_touch_id == Some(pid) {
                    let (lx, ly, inside) = st.map_client_point(client_x, client_y);
                    st.app.on_touch_ui_move(lx, ly, inside, vp);
                }
                mutated = true;
            }
            if mutated {
                pump_after_app_mutation(&st_rc);
                event.prevent_default();
            }
        })?;
    }
    {
        let st_rc = state.clone();
        let canvas_pu = canvas.clone();
        add_listener(canvas_target, "pointerup", move |event: PointerEvent| {
            if event.pointer_type() == "mouse" {
                return;
            }
            let pid = event.pointer_id();
            let canvas_el: &Element = canvas_pu.as_ref();
            let _ = canvas_el.release_pointer_capture(pid);
            let client_x = event.client_x() as f32;
            let client_y = event.client_y() as f32;
            let mut mutated = false;
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let (w, h) = st.raw_window_css_size();
                let vp = st.compute_current_viewport();
                st.app.on_touch_release_at(pid, client_x, client_y, w, h, vp);
                if st.ui_fallback_touch_id == Some(pid) {
                    st.ui_fallback_touch_id = None;
                    let vp = st.compute_current_viewport();
                    let (lx, ly, inside) = st.map_client_point(client_x, client_y);
                    st.app.on_touch_ui_move(lx, ly, inside, vp);
                    st.app.on_touch_ui_up();
                }
                mutated = true;
            }
            if mutated {
                pump_after_app_mutation(&st_rc);
                event.prevent_default();
            }
        })?;
    }
    {
        let st_rc = state.clone();
        let canvas_pc = canvas.clone();
        add_listener(
            canvas_target,
            "pointercancel",
            move |event: PointerEvent| {
                if event.pointer_type() == "mouse" {
                    return;
                }
                let pid = event.pointer_id();
                let canvas_el: &Element = canvas_pc.as_ref();
                let _ = canvas_el.release_pointer_capture(pid);
                let mut mutated = false;
                if let Ok(mut st) = st_rc.try_borrow_mut() {
                    st.app.on_touch_pointer_up(pid, true);
                    if st.ui_fallback_touch_id == Some(pid) {
                        st.ui_fallback_touch_id = None;
                        st.app.on_touch_ui_up();
                    }
                    mutated = true;
                }
                if mutated {
                    pump_after_app_mutation(&st_rc);
                }
            },
        )?;
    }

    // Window mousemove: desktop mouse & automation tracking (guarded against synthetic touch echo).
    {
        let st_rc = state.clone();
        add_listener(win_target, "pointermove", move |event: PointerEvent| {
            if event.pointer_type() != "mouse" { return; }
            let mut mutated = false;
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let (css_x, css_y, inside) =
                    st.map_client_point(event.client_x() as f32, event.client_y() as f32);
                let vp = st.compute_current_viewport();
                st.last_viewport = vp;
                st.app.sync_mouse_buttons(event.buttons());
                st.app.on_pointer_move(css_x, css_y, inside, vp);
                mutated = true;
            }
            if mutated {
                pump_after_app_mutation(&st_rc);
            }
        })?;
    }

    // Canvas mousedown: unlock WebAudio, hit-test menu/text-fields & mouse fire.
    {
        let st_rc = state.clone();
        add_listener(canvas_target, "pointerdown", move |event: PointerEvent| {
            if event.pointer_type() != "mouse" { return; }
            let mixer_opt = st_rc.try_borrow().ok().map(|st| st.mixer.clone());
            if let Some(ref mixer) = mixer_opt {
                crate::WebAudioMixer::unlock_or_resume(mixer);
            }
            let mut mutated = false;
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let (css_x, css_y, _inside) =
                    st.map_client_point(event.client_x() as f32, event.client_y() as f32);
                let vp = st.compute_current_viewport();
                st.last_viewport = vp;
                st.app.on_pointer_down(css_x, css_y, event.button(), vp);
                mutated = true;
            }
            if mutated {
                pump_after_app_mutation(&st_rc);
                // Prevent browser default canvas click from stealing focus away from `#tank-ime-input`.
                let keep_ime_focus = st_rc
                    .try_borrow()
                    .map(|st| st.app.has_active_text_field())
                    .unwrap_or(false);
                if keep_ime_focus {
                    event.prevent_default();
                }
            }
        })?;
    }

    // Window mouseup: release mouse fire / slider drag even if pointer drifted outside canvas.
    {
        let st_rc = state.clone();
        add_listener(win_target, "pointerup", move |event: PointerEvent| {
            if event.pointer_type() != "mouse" { return; }
            let mut mutated = false;
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.app.sync_mouse_buttons(event.buttons());
                st.app.on_pointer_up(event.button());
                mutated = true;
            }
            if mutated {
                pump_after_app_mutation(&st_rc);
            }
        })?;
    }

    // Canvas mouseleave: clear hover/inside flag.
    {
        let st_rc = state.clone();
        add_listener(canvas_target, "pointerleave", move |event: PointerEvent| {
            if event.pointer_type() != "mouse" { return; }
            let mut mutated = false;
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.app.on_pointer_leave();
                mutated = true;
            }
            if mutated {
                pump_after_app_mutation(&st_rc);
            }
        })?;
    }

    // Canvas contextmenu: suppress browser context menu during combat/menu clicks.
    add_listener(canvas_target, "contextmenu", move |event: MouseEvent| {
        event.prevent_default();
    })?;

    // Drag-and-drop `.ttrep` replay import on window.
    add_listener(win_target, "dragover", move |event: DragEvent| {
        event.prevent_default();
        if let Some(dt) = event.data_transfer() {
            dt.set_drop_effect("copy");
        }
    })?;
    {
        let st_rc = state.clone();
        add_listener(win_target, "drop", move |event: DragEvent| {
            event.prevent_default();
            if let Some(file) = event
                .data_transfer()
                .and_then(|dt| dt.files())
                .and_then(|fl| fl.get(0))
            {
                read_replay_file_blob(&st_rc, file);
            }
        })?;
    }

    // Hidden `#tank-replay-file` `<input type="file">` change handler.
    let replay_input_opt = state
        .try_borrow()
        .ok()
        .and_then(|st| st.replay_file_input.clone());
    if let Some(replay_input) = replay_input_opt {
        let input_target: &EventTarget = replay_input.as_ref();
        let st_rc = state.clone();
        let input_for_cb = replay_input.clone();
        add_listener(input_target, "change", move |_event: Event| {
            if let Some(file) = input_for_cb.files().and_then(|fl| fl.get(0)) {
                read_replay_file_blob(&st_rc, file);
            }
        })?;
    }

    // Transparent anchored `#tank-ime-input` Chinese IME & paste listeners.
    let ime_input_opt = state.try_borrow().ok().and_then(|st| st.ime_input.clone());
    if let Some(ime_input) = ime_input_opt {
        let ime_target: &EventTarget = ime_input.as_ref();

        {
            let st_rc = state.clone();
            let input_cb = ime_input.clone();
            add_listener(ime_target, "compositionstart", move |_event: Event| {
                let mut mutated = false;
                if let Ok(mut st) = st_rc.try_borrow_mut() {
                    st.ime_composing = true;
                    if let Some(fid) = st.ime_active_field_id {
                        st.app.on_ime_text_changed(fid, &input_cb.value(), true);
                        mutated = true;
                    }
                }
                if mutated {
                    pump_after_app_mutation(&st_rc);
                }
            })?;
        }
        {
            let st_rc = state.clone();
            let input_cb = ime_input.clone();
            add_listener(ime_target, "compositionend", move |_event: Event| {
                let mut mutated = false;
                if let Ok(mut st) = st_rc.try_borrow_mut() {
                    st.ime_composing = false;
                    if let Some(fid) = st.ime_active_field_id {
                        st.app.on_ime_text_changed(fid, &input_cb.value(), false);
                        mutated = true;
                    }
                }
                if mutated {
                    pump_after_app_mutation(&st_rc);
                }
            })?;
        }
        {
            let st_rc = state.clone();
            let input_cb = ime_input.clone();
            add_listener(ime_target, "input", move |_event: Event| {
                let mut mutated = false;
                if let Ok(mut st) = st_rc.try_borrow_mut() {
                    let composing = st.ime_composing;
                    if let Some(fid) = st.ime_active_field_id {
                        st.app
                            .on_ime_text_changed(fid, &input_cb.value(), composing);
                        mutated = true;
                    }
                }
                if mutated {
                    pump_after_app_mutation(&st_rc);
                }
            })?;
        }
        {
            let st_rc = state.clone();
            let input_cb = ime_input.clone();
            add_listener(ime_target, "keydown", move |event: KeyboardEvent| {
                event.stop_propagation();
                if event.is_composing() || event.key_code() == 229 {
                    return;
                }
                let code = event.code();
                if code == "Enter" || code == "NumpadEnter" || code == "Escape" {
                    event.prevent_default();
                    let committed = {
                        let Ok(mut st) = st_rc.try_borrow_mut() else {
                            return;
                        };
                        st.ime_composing = false;
                        if let Some(fid) = st.ime_active_field_id.take() {
                            st.app.on_ime_text_changed(fid, &input_cb.value(), false);
                            st.app.on_ime_commit_or_blur(fid);
                            true
                        } else {
                            false
                        }
                    };
                    let html_el: &HtmlElement = input_cb.as_ref();
                    let _ = html_el.blur();
                    if committed {
                        pump_after_app_mutation(&st_rc);
                    }
                }
            })?;
        }
        {
            let st_rc = state.clone();
            let input_cb = ime_input.clone();
            add_listener(ime_target, "blur", move |_event: Event| {
                let committed = {
                    let Ok(mut st) = st_rc.try_borrow_mut() else {
                        return;
                    };
                    st.ime_composing = false;
                    if let Some(fid) = st.ime_active_field_id.take() {
                        st.app.on_ime_text_changed(fid, &input_cb.value(), false);
                        st.app.on_ime_commit_or_blur(fid);
                        true
                    } else {
                        false
                    }
                };
                if committed {
                    pump_after_app_mutation(&st_rc);
                }
            })?;
        }
    }

    Ok(())
}

/// Pure-Rust asynchronous loader for all 75 original 4399 PNG textures.
/// Probes `/assets/skins/<first>` first and falls back to `/assets/skins/4399_original/<path>`
/// so zero 404 storms occur on either server layout.
fn start_pure_rust_skin_loader(
    window: Window,
    state_weak: Weak<RefCell<PlayShellState>>,
    loader_rc: Rc<RefCell<PendingSkinLoader>>,
) {
    let paths = default_4399_skin_paths();
    if paths.is_empty() {
        if let Ok(mut loader) = loader_rc.try_borrow_mut() {
            loader.finished = true;
        }
        return;
    }

    let first_path = paths[0];
    let probe_url = format!("{PRIMARY_SKIN_BASE}/{first_path}");
    let probe_promise = window.fetch_with_str(&probe_url);

    let win_ok = window.clone();
    let weak_ok = state_weak.clone();
    let loader_ok = loader_rc.clone();
    let on_probe_ok = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
        let use_primary = val
            .dyn_into::<Response>()
            .map(|resp| resp.ok())
            .unwrap_or(false);
        let base = if use_primary {
            PRIMARY_SKIN_BASE
        } else {
            FALLBACK_SKIN_BASE
        };
        fetch_all_skins_from_base(win_ok.clone(), base, weak_ok.clone(), loader_ok.clone());
    });

    let win_err = window;
    let weak_err = state_weak;
    let loader_err = loader_rc.clone();
    let on_probe_err =
        Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
            fetch_all_skins_from_base(
                win_err.clone(),
                FALLBACK_SKIN_BASE,
                weak_err.clone(),
                loader_err.clone(),
            );
        });

    let _ = probe_promise.then2(&on_probe_ok, &on_probe_err);
    if let Ok(mut loader) = loader_rc.try_borrow_mut() {
        loader.closures.push(on_probe_ok);
        loader.closures.push(on_probe_err);
    }
}

fn fetch_all_skins_from_base(
    window: Window,
    base_prefix: &'static str,
    state_weak: Weak<RefCell<PlayShellState>>,
    loader_rc: Rc<RefCell<PendingSkinLoader>>,
) {
    let paths = default_4399_skin_paths();
    for &rel_path in paths {
        let url = format!("{base_prefix}/{rel_path}");
        let fetch_promise = window.fetch_with_str(&url);

        let loader_resp = loader_rc.clone();
        let weak_resp = state_weak.clone();
        let on_resp =
            Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |resp_val: JsValue| {
                let Ok(resp) = resp_val.dyn_into::<Response>() else {
                    finish_one_skin(&loader_resp, &weak_resp, None);
                    return;
                };
                if !resp.ok() {
                    finish_one_skin(&loader_resp, &weak_resp, None);
                    return;
                }
                let Ok(buf_promise) = resp.array_buffer() else {
                    finish_one_skin(&loader_resp, &weak_resp, None);
                    return;
                };

                let loader_buf_ok = loader_resp.clone();
                let weak_buf_ok = weak_resp.clone();
                let on_buf_ok = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(
                    move |buf_val: JsValue| {
                        let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
                        finish_one_skin(&loader_buf_ok, &weak_buf_ok, Some((rel_path, bytes)));
                    },
                );

                let loader_buf_err = loader_resp.clone();
                let weak_buf_err = weak_resp.clone();
                let on_buf_err =
                    Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
                        finish_one_skin(&loader_buf_err, &weak_buf_err, None);
                    });

                let _ = buf_promise.then2(&on_buf_ok, &on_buf_err);
                if let Ok(mut loader) = loader_resp.try_borrow_mut() {
                    loader.closures.push(on_buf_ok);
                    loader.closures.push(on_buf_err);
                }
            });

        let loader_err = loader_rc.clone();
        let weak_err = state_weak.clone();
        let on_err = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
            finish_one_skin(&loader_err, &weak_err, None);
        });

        let _ = fetch_promise.then2(&on_resp, &on_err);
        if let Ok(mut loader) = loader_rc.try_borrow_mut() {
            loader.closures.push(on_resp);
            loader.closures.push(on_err);
        }
    }
}

fn finish_one_skin(
    loader_rc: &Rc<RefCell<PendingSkinLoader>>,
    state_weak: &Weak<RefCell<PlayShellState>>,
    loaded: Option<(&'static str, Vec<u8>)>,
) {
    let should_apply = {
        let Ok(mut loader) = loader_rc.try_borrow_mut() else {
            return;
        };
        if loader.finished {
            return;
        }
        if let Some((rel_path, bytes)) = loaded {
            if !bytes.is_empty() {
                loader.pack.insert(rel_path, bytes);
                loader.loaded_count += 1;
            }
        }
        loader.completed += 1;
        if loader.completed >= loader.total {
            loader.finished = true;
            loader.loaded_count > 0
        } else {
            false
        }
    };

    if should_apply {
        let Some(state_rc) = state_weak.upgrade() else {
            return;
        };
        let Ok(loader) = loader_rc.try_borrow() else {
            return;
        };
        let Ok(mut st) = state_rc.try_borrow_mut() else {
            return;
        };
        // Built a few milliseconds per frame by `pump_skin_build`, so the menu stays
        // clickable meanwhile; it shows the plain drawn look until the skin is ready.
        st.skin_build = SkinBuilder::new(loader.pack.clone()).map(|builder| PendingSkinBuild {
            builder,
            pack: loader.pack.clone(),
            files: loader.loaded_count as u32,
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_saved_seat_does_not_hide_the_servers_other_seats() {
        let only_seat0 = super::portrait_seats_from_server(0b1).collect::<Vec<_>>();
        assert_eq!(only_seat0, vec![1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(super::portrait_seats_from_server(0).count(), 8);
        assert_eq!(super::portrait_seats_from_server(0xff).count(), 0);
    }

    use super::*;

    #[test]
    fn url_search_parser_handles_seed_brawl_large_mouse_and_autostart() {
        let cfg = PlayBootConfig::from_search(
            "?seed=4399&brawl=1&large=true&mouse=classic&preset=2p&autostart=1",
            12345,
        );
        assert_eq!(cfg.seed, 4399);
        assert!(cfg.brawl);
        assert!(cfg.large_maze);
        assert!(matches!(cfg.mouse_mode, Some(MouseMode::Classic)));
        assert!(matches!(cfg.preset, Some(DuelPreset::LocalTwo)));
        assert!(cfg.autostart);
        assert_eq!(cfg.mouse_mode.map(mouse_mode_name), Some("classic"));

        let def = PlayBootConfig::from_search("", 0);
        assert_ne!(def.seed, 0);
        assert!(!def.brawl);
        assert!(!def.large_maze);
        assert!(def.mouse_mode.is_none());
        assert!(!def.autostart);
        assert!(!def.has_online_params());

        let hex_new = PlayBootConfig::from_search("?seed=0x10&mouse=new", 99);
        assert_eq!(hex_new.seed, 16);
        assert_eq!(hex_new.mouse_mode.map(mouse_mode_name), Some("new"));
    }

    #[test]
    fn url_search_parser_decodes_online_invite_utf8_and_ws_params() {
        let cfg = PlayBootConfig::from_search(
            "?tab=online&room=room_4399&name=%E8%8E%B1%E5%8D%A1+Pro&ws=wss%3A%2F%2F175.178.241.22%2Fws",
            42,
        );
        assert!(cfg.tab_online);
        assert_eq!(cfg.explicit_tab, Some(MenuTab::Online));
        assert_eq!(cfg.room_id.as_deref(), Some("room_4399"));
        assert_eq!(cfg.player_name.as_deref(), Some("莱卡 Pro"));
        assert_eq!(cfg.ws_url.as_deref(), Some("wss://175.178.241.22/ws"));
        assert_eq!(
            derive_default_ws_url("https:", "example.com:8443"),
            "wss://example.com:8443/ws"
        );
        assert_eq!(
            derive_default_ws_url("http:", "127.0.0.1:18080"),
            "ws://127.0.0.1:18080/ws"
        );
    }

    #[test]
    fn soft_landscape_inverse_pointer_and_pending_replay_queue_roundtrip() {
        // Portrait 390x844 rotated +90deg clockwise around (390, 0) -> logical 844x390.
        let (lx_tl, ly_tl, in_tl) =
            map_client_to_logical_canvas(390.0, 0.0, 390.0, 844.0, 0.0, 0.0, 390.0, 844.0, true);
        assert!((lx_tl - 0.0).abs() < 1e-4 && (ly_tl - 0.0).abs() < 1e-4 && in_tl);

        let (lx_mid, ly_mid, in_mid) =
            map_client_to_logical_canvas(195.0, 422.0, 390.0, 844.0, 0.0, 0.0, 390.0, 844.0, true);
        assert!((lx_mid - 422.0).abs() < 1e-4 && (ly_mid - 195.0).abs() < 1e-4 && in_mid);

        // Legacy TSV pending replay migration decoder.
        let legacy_tsv = "duel_%E8%8E%B1%E5%8D%A1\t5454525001\nonline_8p\tdeadbeef";
        let expected = vec![
            (String::from("duel_莱卡"), vec![0x54, 0x54, 0x52, 0x50, 0x01]),
            (String::from("online_8p"), vec![0xde, 0xad, 0xbe, 0xef]),
        ];
        assert_eq!(deserialize_pending_replays(legacy_tsv), expected);

        #[derive(Debug)]
        enum MockConn {
            Disconnected,
            Connecting,
            Lobby,
            InMatch,
        }
        assert_eq!(online_state_label(&MockConn::Disconnected), "disconnected");
        assert_eq!(online_state_label(&MockConn::Connecting), "connecting");
        assert_eq!(online_state_label(&MockConn::Lobby), "lobby");
        assert_eq!(online_state_label(&MockConn::InMatch), "match");
    }

    #[test]
    fn soft_landscape_cw90_safe_area_mapping_matches_physical_edges() {
        assert_eq!(
            map_physical_safe_area_to_logical(47.0, 2.0, 34.0, 0.0, true),
            (2.0, 34.0, 0.0, 47.0)
        );
        assert_eq!(
            map_physical_safe_area_to_logical(47.0, 2.0, 34.0, 0.0, false),
            (47.0, 2.0, 34.0, 0.0)
        );
    }

    #[test]
    fn fnv1a64_digest_and_base64_roundtrip_deterministically() {
        assert_eq!(fnv1a64_hex(b""), "cbf29ce484222325");
        assert_eq!(fnv1a64_hex(b"foobar"), "85944171f73967e8");

        let payload = b"TTRP\x02\x00\x43\x99\xff\x01hello_tank";
        let d1 = fnv1a64_hex(payload);
        let d2 = fnv1a64_hex(payload);
        assert_eq!(d1, d2);
        assert_eq!(d1.len(), 16);
        assert!(d1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let all_bytes: Vec<u8> = (0u8..=255).collect();
        assert_eq!(
            decode_base64(&encode_base64(&all_bytes)).as_deref(),
            Some(all_bytes.as_slice())
        );
        for len in 0..=67 {
            let sample: Vec<u8> = (0..len).map(|i| ((i * 73 + 19) & 0xff) as u8).collect();
            let b64 = encode_base64(&sample);
            assert_eq!(decode_base64(&b64).as_deref(), Some(sample.as_slice()));
        }
        assert!(decode_base64("abcde").is_none());
        assert!(decode_base64("a=bc").is_none());
    }

    #[test]
    fn replay_outbox_v2_and_browser_local_ring_json_roundtrip_and_dedup() {
        let bytes_a = vec![0x54, 0x54, 0x52, 0x50, 0x02, 0x10, 0x20];
        let bytes_b = vec![0x54, 0x54, 0x52, 0x50, 0x02, 0xaa, 0xbb, 0xcc];
        let digest_a = fnv1a64_hex(&bytes_a);
        let digest_b = fnv1a64_hex(&bytes_b);

        let outbox = vec![
            ReplayOutboxEntry {
                digest: digest_a.clone(),
                tag: String::from("duel_\"莱卡\"\\v2"),
                bytes: bytes_a.clone(),
            },
            ReplayOutboxEntry {
                digest: digest_b.clone(),
                tag: String::from("online_room_8p"),
                bytes: bytes_b.clone(),
            },
        ];
        let outbox_json = serialize_replay_outbox_json(&outbox);
        let mut parsed_outbox = parse_replay_outbox_json(&outbox_json);
        assert_eq!(parsed_outbox, outbox);

        // Removing only one confirmed digest preserves remaining sibling outbox entries.
        parsed_outbox.retain(|e| e.digest != digest_a);
        assert_eq!(parsed_outbox.len(), 1);
        assert_eq!(parsed_outbox[0].digest, digest_b);

        // Browser-local replay ring: newest-first ordering, digest deduplication, 12-cap & 8-persist slice.
        let mut ring: Vec<BrowserLocalReplay> = Vec::new();
        for idx in 0u8..15 {
            let b = vec![0x54, 0x54, 0x52, 0x50, idx];
            upsert_local_replay_ring(
                &mut ring,
                BrowserLocalReplay {
                    digest: fnv1a64_hex(&b),
                    tag: format!("match_{idx}"),
                    bytes: b,
                },
            );
        }
        assert_eq!(ring.len(), MAX_MEMORY_LOCAL_REPLAYS);
        assert_eq!(ring[0].tag, "match_14");
        assert_eq!(ring[11].tag, "match_3");

        // Re-inserting an existing digest moves it to index 0 without growing length.
        let dup_bytes = vec![0x54, 0x54, 0x52, 0x50, 5];
        upsert_local_replay_ring(
            &mut ring,
            BrowserLocalReplay {
                digest: fnv1a64_hex(&dup_bytes),
                tag: String::from("match_5_updated"),
                bytes: dup_bytes,
            },
        );
        assert_eq!(ring.len(), MAX_MEMORY_LOCAL_REPLAYS);
        assert_eq!(ring[0].tag, "match_5_updated");

        let persisted_slice = &ring[..MAX_PERSISTED_LOCAL_REPLAYS];
        let ring_json = serialize_local_replay_ring_json(persisted_slice);
        assert!(ring_json.contains("\"size\":5"));
        let decoded_ring = parse_local_replay_ring_json(&ring_json);
        assert_eq!(decoded_ring, persisted_slice);
    }

    // localStorage writes are atomic across replacement of one key; setting an
    // effective shared quota lets this test exercise real production 403 transfer code.
    #[derive(Default)]
    struct QuotaStorage {
        data: RefCell<HashMap<String, String>>,
        limit: std::cell::Cell<usize>,
    }
    impl ReplayStorage for QuotaStorage {
        fn read(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.data.borrow().get(key).cloned())
        }
        fn write(&self, key: &str, value: &str) -> bool {
            let mut data = self.data.borrow_mut();
            let occupied: usize = data.iter().filter(|(k, _)| k.as_str() != key)
                .map(|(_, v)| v.len()).sum();
            if occupied + value.len() > self.limit.get() { return false; }
            data.insert(key.into(), value.into());
            true
        }
        fn erase(&self, key: &str) -> bool {
            self.data.borrow_mut().remove(key);
            true
        }
    }

    fn test_record(tag: &str, bytes: Vec<u8>) -> ReplayOutboxEntry {
        ReplayOutboxEntry { digest: fnv1a64_hex(&bytes), tag: tag.into(), bytes }
    }

    // Valid v2 with one recorded mouse action on every physics tick, not padding.
    fn long_mouse_match(ticks: u32) -> Vec<u8> {
        let mut raw = b"TTRP\x02".to_vec();
        raw.extend(4399u64.to_le_bytes());
        raw.extend([2, 0, 5, 1, 3]); // two players, generated maze, classic rules
        raw.extend(1.0f64.to_le_bytes());
        raw.extend([2, 0, b'P', b'1', 2, 0, b'P', b'2']);
        raw.extend(ticks.to_le_bytes());
        raw.resize(raw.len() + ticks as usize * 2, 0);
        raw.extend(0u32.to_le_bytes()); // no initial snapshot; use seed
        raw.extend(ticks.to_le_bytes());
        for tick in 0..ticks {
            raw.extend(tick.to_le_bytes());
            raw.extend([1, 0]); // MouseAim, first seat
            raw.extend(((tick % 692) as f32 + 0.25).to_le_bytes());
            raw.extend(((tick % 480) as f32 + 0.5).to_le_bytes());
        }
        raw
    }

    #[test]
    fn denied_403_quota_keeps_long_mouse_replay_playable_and_releases_only_durable_digests() {
        let db = QuotaStorage::default();
        db.limit.set(4_000_000);
        let small = test_record("短局", long_mouse_match(20));
        let long = test_record("鼠标长局", long_mouse_match(35_840));
        assert_eq!(long.bytes.len(), 573_486);
        assert!(upsert_replay_in_outbox_storage(&db, &small));
        assert!(upsert_replay_in_outbox_storage(&db, &long));
        // One small transfer fits, but the long item cannot coexist on disk in both keys.
        db.limit.set(db.read(STORAGE_REPLAY_OUTBOX_V2_KEY).unwrap().unwrap().len() + 1024);
        let mut memory = Vec::new();
        assert_eq!(recover_denied_replays(Some(&db), &mut memory, None), (true, true));
        let durable = parse_local_replay_ring_json(&db.read(STORAGE_LOCAL_REPLAYS_V1_KEY).unwrap().unwrap());
        assert_eq!(durable, std::slice::from_ref(&small));
        assert_eq!(read_outbox(&db).unwrap(), std::slice::from_ref(&long));
        assert_eq!(memory, [long.clone(), small.clone()]);
        assert!(build_merged_replay_catalog_json(&memory, "[]").contains(&format!("local-replay://{}", long.digest)));
        let playback = tank_client::replay_player::ReplayPlayer::from_ttrep_bytes(&memory[0].bytes).unwrap();
        assert_eq!(playback.replay().total_ticks, 35_840);
        assert_eq!(playback.raw_bytes(), Some(long.bytes.as_slice())); // same bytes offered for export

        // Reload + space recovered: the retained outbox rescues the long entry;
        // the successful digest is ACKed and no sibling is lost.
        db.limit.set(4_000_000);
        let mut restored = durable;
        assert_eq!(recover_denied_replays(Some(&db), &mut restored, None), (true, false));
        assert!(db.read(STORAGE_REPLAY_OUTBOX_V2_KEY).unwrap().is_none());
        assert_eq!(parse_local_replay_ring_json(&db.read(STORAGE_LOCAL_REPLAYS_V1_KEY).unwrap().unwrap()), [long, small]);
    }

    #[test]
    fn full_outbox_fails_without_erasing_siblings_and_new_replay_remains_in_session() {
        let db = QuotaStorage::default();
        db.limit.set(2_000);
        let old = test_record("old", long_mouse_match(4));
        let new = test_record("new", long_mouse_match(200));
        assert!(upsert_replay_in_outbox_storage(&db, &old));
        assert!(!upsert_replay_in_outbox_storage(&db, &new));
        assert_eq!(read_outbox(&db).unwrap(), std::slice::from_ref(&old));
        // Also covers a new remote-origin save not previously present in the outbox.
        let mut memory = Vec::new();
        assert_eq!(recover_denied_replays(Some(&db), &mut memory, Some(new.clone())), (true, true));
        assert_eq!(memory, [new, old]);
        let mut bound = Vec::new();
        upsert_local_replay_ring(&mut bound, test_record("4 MiB", vec![0; 4 * 1024 * 1024]));
        upsert_local_replay_ring(&mut bound, test_record("over limit", vec![0; 4 * 1024 * 1024 + 1]));
        assert_eq!(bound.len(), 1);
        assert_eq!(bound[0].tag, "4 MiB");
    }

    #[test]
    fn merged_replay_catalog_json_prepends_browser_local_entries_ahead_of_server_catalog() {
        let b_old = vec![0x54, 0x54, 0x52, 0x50, 0x01, 0x01];
        let b_new = vec![0x54, 0x54, 0x52, 0x50, 0x02, 0x02, 0x03];
        let d_old = fnv1a64_hex(&b_old);
        let d_new = fnv1a64_hex(&b_new);

        let mut ring = Vec::new();
        upsert_local_replay_ring(
            &mut ring,
            BrowserLocalReplay {
                digest: d_old.clone(),
                tag: String::from("duel 莱卡.ttrep"),
                bytes: b_old,
            },
        );
        upsert_local_replay_ring(
            &mut ring,
            BrowserLocalReplay {
                digest: d_new.clone(),
                tag: String::from("online/8p#1"),
                bytes: b_new,
            },
        );

        let server_obj_json = r#"{"replays":[{"file":"1700000000_001_duel.ttrep","title":"[本机] duel","subtitle":"自动录制","size_bytes":256,"url":"/replays/1700000000_001_duel.ttrep"}]}"#;
        let merged = build_merged_replay_catalog_json(&ring, server_obj_json);
        let expected_new_file = format!("[本机浏览器] online_8p_1_{}.ttrep", &d_new[..8]);
        let expected_old_file = format!("[本机浏览器] duel_莱卡_{}.ttrep", &d_old[..8]);
        let expected_new_url = format!("local-replay://{d_new}");

        let pos_new = merged.find(&expected_new_file).expect("newest local entry");
        let pos_old = merged.find(&expected_old_file).expect("older local entry");
        let pos_srv = merged
            .find("1700000000_001_duel.ttrep")
            .expect("server replay entry");
        assert!(pos_new < pos_old && pos_old < pos_srv);
        assert!(merged.contains(&expected_new_url));
        assert!(merged.contains("\"size_bytes\":7"));

        let merged_from_array = build_merged_replay_catalog_json(
            &ring,
            r#"[{"file":"sample.ttrep","url":"/sample_replays/sample.ttrep"}]"#,
        );
        assert!(merged_from_array.contains("sample.ttrep"));
        assert!(merged_from_array.contains(&expected_new_file));

        let merged_empty_srv = build_merged_replay_catalog_json(&ring, "");
        assert!(merged_empty_srv.starts_with('[') && merged_empty_srv.ends_with(']'));

        let mut app = ClientApp::new(0x4399, None);
        app.set_replays_catalog_json(&merged);
    }

    #[test]
    fn reconnect_session_json_roundtrip_and_ws_url_normalization() {
        assert!(is_loopback_hostname("127.0.0.1"));
        assert!(is_loopback_hostname(" localhost "));
        assert!(is_loopback_hostname("LOCALHOST"));
        assert!(is_loopback_hostname("[::1]"));
        assert!(is_loopback_hostname("::1"));
        assert!(!is_loopback_hostname("192.168.10.57"));
        assert!(!is_loopback_hostname("175.178.241.22"));
        assert!(!is_loopback_hostname(""));

        assert_eq!(
            normalize_ws_url("  WS://LocalHost:18080/ws/  "),
            "ws://localhost:18080/ws"
        );
        assert_eq!(
            normalize_ws_url("WSS://Example.COM:8443/ws"),
            "wss://example.com:8443/ws"
        );
        assert_eq!(normalize_ws_url("ｗｓ://non-ascii"), "ｗｓ://non-ascii");

        let rec = ReconnectSessionRecord {
            ws_url: String::from("  WSS://175.178.241.22:8443/ws/ "),
            room_id: String::from("  arena_4399 "),
            player_name: String::from(" 四三九九高手 "),
            role: String::from("Human"),
            token: u128::MAX,
        };
        let json = encode_reconnect_session_json(&rec);
        assert!(json.contains("\"token\":\"340282366920938463463374607431768211455\""));
        let decoded = decode_reconnect_session_json(&json).expect("decode valid reconnect record");
        assert_eq!(decoded.ws_url, "wss://175.178.241.22:8443/ws");
        assert_eq!(decoded.room_id, "arena_4399");
        assert_eq!(decoded.player_name, "四三九九高手");
        assert_eq!(decoded.role, "human");
        assert_eq!(decoded.token, u128::MAX);

        let spec_json = r#"{"ws_url":"ws://127.0.0.1:18080/ws","room_id":"r1","player_name":"观战者","role":"spectator","token":"987654321","extra":true}"#;
        let spec_dec = decode_reconnect_session_json(spec_json).expect("decode spectator record");
        assert_eq!(spec_dec.role, "spectator");
        assert_eq!(spec_dec.token, 987_654_321);

        assert!(decode_reconnect_session_json(
            r#"{"ws_url":"ws://127.0.0.1:18080/ws","room_id":"r1","player_name":"p","role":"human","token":"0"}"#
        )
        .is_none());
        assert!(decode_reconnect_session_json(
            r#"{"ws_url":"ws://127.0.0.1:18080/ws","room_id":"r1","player_name":"p","role":"bot_bridge","token":"42"}"#
        )
        .is_none());

        #[derive(Debug)]
        enum MockRole {
            Human,
            Spectator,
            BotBridge,
            ServerLaika,
        }
        assert_eq!(seat_role_tag(&MockRole::Human), "human");
        assert_eq!(seat_role_tag(&MockRole::Spectator), "spectator");
        assert_eq!(seat_role_tag(&MockRole::BotBridge), "bot_bridge");
        assert_eq!(seat_role_tag(&MockRole::ServerLaika), "server_laika");
    }

    #[test]
    fn dpr_cap_adapts_between_desktop_and_high_density_mobile() {
        assert_eq!(select_max_dpr(1920.0, 1080.0, 2.5), DESKTOP_MAX_DPR);
        assert_eq!(
            select_max_dpr(844.0, 390.0, 3.0),
            MOBILE_HIGH_DENSITY_MAX_DPR
        );
        assert_eq!(select_max_dpr(844.0, 390.0, 2.0), DESKTOP_MAX_DPR);
        assert_ne!(splitmix64_nonzero(0), 0);
    }
}

#[cfg(test)]
mod t8_storage_contracts {
    use super::*;
    #[test] fn size_before_read_and_compact_four_mib_roundtrip() {
        let n=MAX_REPLAY_STORAGE_ITEM_BYTES;
        assert!(valid_replay_file_size(n as f64)); assert!(!valid_replay_file_size((n+1) as f64));
        for len in [1,2,3,15,19,n] {
            let bytes:Vec<u8>=(0..len).map(|i| (i.wrapping_mul(71) & 255) as u8).collect();
            let item=BrowserLocalReplay{digest:fnv1a64_hex(&bytes),tag:"offline".into(),bytes};
            let saved=pack_large_replay(&item);
            assert!(saved.encode_utf16().count()*2<5*1024*1024);
            assert_eq!(unpack_large_replay(&saved).unwrap(),item);
        }
    }
}
