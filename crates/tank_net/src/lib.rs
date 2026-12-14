//! 纯净 4399 v4.0 跨平台二进制联机协议（零外部依赖，完整兼容 Native 与 wasm32）。

#![forbid(unsafe_code)]

use std::fmt;

use tank_core::{
    BattleOptions, BattleSettings, CrateSettings, MazeOptions, MAX_PLAYABLE_TANKS, MAX_TANKS,
};

/// Apply the room's extra post-step brawl attempt before checksumming or observing
/// the frame. A failed attempt can consume RNG and still requires a snapshot/record.
pub fn finish_brawl_tick(battle: &mut tank_core::Battle, due: &mut Option<u64>) -> bool {
    battle.finish_legacy_brawl_tick(due)
}

pub const PROTOCOL_MAGIC: [u8; 2] = *b"TT";
pub const NET_PROTOCOL_VERSION: u8 = 1;
pub const DEFAULT_SERVER_PORT: u16 = 18080;
pub const MAX_PLAYERS: usize = MAX_PLAYABLE_TANKS;
pub const SNAPSHOT_BRAWL_EXT_TAG: u8 = 0x42;

pub use tank_core::{decode_input as decode_input_byte, encode_input as encode_input_byte};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetError {
    Truncated,
    InvalidMagic,
    UnsupportedVersion(u8),
    InvalidTag(u8),
    InvalidUtf8,
    LimitExceeded(&'static str),
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "网络帧数据截断"),
            Self::InvalidMagic => write!(f, "网络帧魔数无效"),
            Self::UnsupportedVersion(v) => write!(f, "不支持的网络协议版本: {v}"),
            Self::InvalidTag(t) => write!(f, "未知消息或枚举标记: {t}"),
            Self::InvalidUtf8 => write!(f, "字符串 UTF-8 解码失败"),
            Self::LimitExceeded(ctx) => write!(f, "字段超出安全长度上限: {ctx}"),
        }
    }
}

impl std::error::Error for NetError {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum SeatRole {
    #[default]
    Human = 0,
    BotBridge = 1,
    ServerLaika = 2,
    Spectator = 3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExpectedSeatSpec {
    pub slot: u8,
    pub role: SeatRole,
    pub team: Option<u8>,
}

impl SeatRole {
    fn from_u8(v: u8) -> Result<Self, NetError> {
        match v {
            0 => Ok(Self::Human),
            1 => Ok(Self::BotBridge),
            2 => Ok(Self::ServerLaika),
            3 => Ok(Self::Spectator),
            _ => Err(NetError::InvalidTag(v)),
        }
    }
}

/// 纯 4399 房间配置（包含原版 4399 参数及乱斗/大地图/2v2 对局模式开关）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoomConfig {
    pub max_tanks: u8,
    pub max_bullets: u8,
    pub use_smooth_collision: bool,
    pub crate_max: u8,
    pub crate_interval_mult: f64,
    /// Legacy additive timer only. New modes are mutually exclusive with it.
    pub brawl_mode: bool,
    pub mode: tank_core::MatchMode,
    pub spread_spawns: bool,
    pub large_maze: bool,
    pub team_2v2: bool,
}

impl Default for RoomConfig {
    fn default() -> Self {
        Self {
            max_tanks: 4,
            max_bullets: 5,
            use_smooth_collision: true,
            crate_max: 3,
            crate_interval_mult: 1.0,
            mode: tank_core::MatchMode::Classic,
            brawl_mode: false,
            spread_spawns: false,
            large_maze: false,
            team_2v2: false,
        }
    }
}

impl RoomConfig {
    pub fn to_battle_options(self) -> BattleOptions {
        BattleSettings {
            max_bullets: usize::from(self.max_bullets.min(10)),
            use_smooth_collision: self.use_smooth_collision,
        }
        .with_crates(CrateSettings::new(
            usize::from(self.crate_max.min(10)),
            self.crate_interval_mult,
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbySeat {
    pub slot: u8,
    pub occupied: bool,
    pub connected: bool,
    pub role: SeatRole,
    pub ready: bool,
    pub name: String,
    pub team: Option<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchStartInfo {
    pub seed: u64,
    pub tank_count: u8,
    pub fixed_maze: Option<MazeOptions>,
    pub options: BattleOptions,
    pub seat_names: Vec<String>,
    pub your_slot: Option<u8>,
    /// Legacy additive timer only. New modes are mutually exclusive with it.
    pub brawl_mode: bool,
    pub mode: tank_core::MatchMode,
    pub spread_spawns: bool,
    pub team_2v2: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickFrame {
    pub tick: u64,
    pub inputs: Vec<u8>,
    pub server_checksum: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HostAction {
    StartMatch { seed: Option<u64> },
    AddLaika,
    RemoveLaika,
    RestartRound,
    SetConfig(RoomConfig),
    AddBot { bot_kind: u8 },
    SetTeams { len: u8, teams: [u8; 8] },
    StartMatchChecked {
        seed: Option<u64>,
        expected_len: u8,
        expected_seats: [ExpectedSeatSpec; MAX_PLAYERS],
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClientMsg {
    JoinRoom {
        room_id: String,
        player_name: String,
        role: SeatRole,
        reconnect_token: Option<u128>,
    },
    SetReady {
        ready: bool,
    },
    HostCommand(HostAction),
    InputTick {
        tick: u64,
        input_byte: u8,
        client_checksum: Option<u64>,
    },
    /// Explicit cancellation of local controls (menu, blur, IME or touch editor).
    ResetHumanInput {
        tick: u64,
    },
    RequestSnapshot {
        from_tick: u64,
    },
    Ping {
        client_time_ms: u64,
    },
    /// The sender's own portrait (JPEG, PNG, WebP or an animated [`PORTRAIT_ANIM_MAGIC`]
    /// sheet, at most [`MAX_PORTRAIT_BYTES`]); empty clears it. Sending it, even empty, also
    /// tells the server that this client understands [`ServerMsg::Portrait`], so older
    /// clients never receive one. A bridged bot may send it for its own seat.
    SetPortrait {
        bytes: Vec<u8>,
    },
    /// The portrait of another seat: the host may set one for a server bot's seat. Same
    /// picture rules as [`ClientMsg::SetPortrait`]; empty clears it.
    SetSeatPortrait {
        slot: u8,
        bytes: Vec<u8>,
    },
}

/// Largest portrait accepted on the wire, still or animated. It stays under the room
/// server's 64 KiB WebSocket message limit with room for the message header.
pub const MAX_PORTRAIT_BYTES: usize = 60 * 1024;
/// Largest still picture; the web shell compresses to 30 KiB, a little slack is kept.
pub const MAX_STILL_PORTRAIT_BYTES: usize = 32 * 1024;
/// First bytes of an animated portrait: a header then one picture holding every frame,
/// stacked top to bottom.
pub const PORTRAIT_ANIM_MAGIC: &[u8; 4] = b"TTAP";
/// Most frames in an animated portrait.
pub const MAX_PORTRAIT_FRAMES: usize = 12;
/// Shortest and longest time one frame stays on screen.
pub const PORTRAIT_FRAME_MS: std::ops::RangeInclusive<u16> = 40..=2000;
/// Widest or tallest picture a portrait may hold, read from its file header. A small
/// file can claim a huge picture; the browser would then try to decode all of it.
pub const MAX_PORTRAIT_SIDE: u32 = 4096;
/// Most pixels a portrait's picture may hold (2048 × 2048, about 16 MiB once decoded).
/// The web shell makes 144 × 192 stills and 144 × 2304 sheets at most.
pub const MAX_PORTRAIT_PIXELS: u64 = 2048 * 2048;

/// An animated portrait: frame size, how long each frame shows, and the picture that
/// holds all frames stacked vertically (frame `i` starts at row `i * frame_h`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimatedPortrait<'a> {
    pub frame_w: u16,
    pub frame_h: u16,
    pub delays_ms: Vec<u16>,
    /// Where the stacked picture starts inside the whole file.
    pub image_offset: usize,
    pub image: &'a [u8],
}

fn looks_like_still_image(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        || (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
}

/// Width and height a JPEG, PNG or WebP file says it holds, read from its header only.
/// `None` when the header is missing, cut short or of another kind.
pub fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
    let le16 = |at: usize| Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
    let le24 = |at: usize| Some(u32::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?, *bytes.get(at + 2)?, 0]));
    if bytes.starts_with(&[0xFF, 0xD8]) {
        // JPEG: walk the marker segments up to the first start-of-frame.
        let mut at = 2;
        loop {
            if *bytes.get(at)? != 0xFF {
                return None;
            }
            while *bytes.get(at)? == 0xFF {
                at += 1;
            }
            let marker = *bytes.get(at)?;
            at += 1;
            match marker {
                0x01 | 0xD0..=0xD7 => continue,
                // A second start of image, the end, or a scan before any frame header.
                0xD8..=0xDA => return None,
                _ => {}
            }
            let len = usize::from(be16(at)?);
            if len < 2 {
                return None;
            }
            if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                let height = be16(at + 3)?;
                let width = be16(at + 5)?;
                return Some((u32::from(width), u32::from(height)));
            }
            at += len;
        }
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        if bytes.get(12..16)? != b"IHDR" {
            return None;
        }
        let word = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        return Some((word(16)?, word(20)?));
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let data = 20;
        return match bytes.get(12..16)? {
            b"VP8 " => {
                if bytes.get(data + 3..data + 6)? != [0x9D, 0x01, 0x2A] {
                    return None;
                }
                Some((u32::from(le16(data + 6)? & 0x3FFF), u32::from(le16(data + 8)? & 0x3FFF)))
            }
            b"VP8L" => {
                if *bytes.get(data)? != 0x2F {
                    return None;
                }
                let bits = u32::from_le_bytes(bytes.get(data + 1..data + 5)?.try_into().ok()?);
                Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
            }
            b"VP8X" => Some((le24(data + 4)? + 1, le24(data + 7)? + 1)),
            _ => None,
        };
    }
    None
}

/// Whether a JPEG, PNG or WebP picture states a size the shell may decode: both sides
/// within 1..=[`MAX_PORTRAIT_SIDE`] and at most [`MAX_PORTRAIT_PIXELS`] in all.
fn picture_size_ok(bytes: &[u8]) -> bool {
    picture_size(bytes).is_some_and(|(w, h)| {
        (1..=MAX_PORTRAIT_SIDE).contains(&w)
            && (1..=MAX_PORTRAIT_SIDE).contains(&h)
            && u64::from(w) * u64::from(h) <= MAX_PORTRAIT_PIXELS
    })
}

/// The smallest JPEG header [`picture_size`] reads: start of image and a one-component
/// start-of-frame of `width` × `height`, then `tag`. Not a picture a browser can show;
/// tests and offline tools use it to stand in for one.
#[doc(hidden)]
pub fn stand_in_jpeg(width: u16, height: u16, tag: u8) -> Vec<u8> {
    let [h1, h0] = height.to_be_bytes();
    let [w1, w0] = width.to_be_bytes();
    vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, h1, h0, w1, w0, 0x01, 0x01, 0x11, 0x00, tag]
}

/// Reads an animated portrait's header. Layout: `TTAP`, version 1, frame count
/// (2..=[`MAX_PORTRAIT_FRAMES`]), frame width and height (u16 LE, 1..=512), one u16 LE
/// delay in milliseconds per frame (within [`PORTRAIT_FRAME_MS`]), then a JPEG, PNG or
/// WebP picture.
pub fn parse_animated_portrait(bytes: &[u8]) -> Option<AnimatedPortrait<'_>> {
    let rest = bytes.strip_prefix(PORTRAIT_ANIM_MAGIC.as_slice())?;
    let (&version, rest) = rest.split_first()?;
    let (&frames, rest) = rest.split_first()?;
    if version != 1 || !(2..=MAX_PORTRAIT_FRAMES).contains(&usize::from(frames)) || rest.len() < 4 {
        return None;
    }
    let frame_w = u16::from_le_bytes([rest[0], rest[1]]);
    let frame_h = u16::from_le_bytes([rest[2], rest[3]]);
    if !(1..=512).contains(&frame_w) || !(1..=512).contains(&frame_h) {
        return None;
    }
    let rest = &rest[4..];
    let n = usize::from(frames);
    if rest.len() < n * 2 {
        return None;
    }
    let delays_ms: Vec<u16> = rest[..n * 2]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    if delays_ms.iter().any(|d| !PORTRAIT_FRAME_MS.contains(d)) {
        return None;
    }
    let image = &rest[n * 2..];
    if !looks_like_still_image(image) {
        return None;
    }
    Some(AnimatedPortrait { frame_w, frame_h, delays_ms, image_offset: bytes.len() - image.len(), image })
}

/// Builds an animated portrait file (see [`parse_animated_portrait`]). Returns `None`
/// when a value is out of range.
pub fn encode_animated_portrait(frame_w: u16, frame_h: u16, delays_ms: &[u16], image: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(10 + delays_ms.len() * 2 + image.len());
    out.extend_from_slice(PORTRAIT_ANIM_MAGIC);
    out.push(1);
    out.push(u8::try_from(delays_ms.len()).ok()?);
    out.extend_from_slice(&frame_w.to_le_bytes());
    out.extend_from_slice(&frame_h.to_le_bytes());
    for d in delays_ms {
        out.extend_from_slice(&d.to_le_bytes());
    }
    out.extend_from_slice(image);
    parse_animated_portrait(&out)?;
    Some(out)
}

/// Whether `bytes` starts like a JPEG, PNG or WebP file, or is a well-formed animated
/// portrait. Size is checked by [`portrait_bytes_ok`].
pub fn looks_like_portrait_image(bytes: &[u8]) -> bool {
    looks_like_still_image(bytes) || parse_animated_portrait(bytes).is_some()
}

/// Whether `bytes` may be kept and sent as a portrait: a still picture of at most
/// [`MAX_STILL_PORTRAIT_BYTES`], or an animated one of at most [`MAX_PORTRAIT_BYTES`].
/// The picture's header must also state a size within [`MAX_PORTRAIT_SIDE`] and
/// [`MAX_PORTRAIT_PIXELS`].
pub fn portrait_bytes_ok(bytes: &[u8]) -> bool {
    if looks_like_still_image(bytes) {
        bytes.len() <= MAX_STILL_PORTRAIT_BYTES && picture_size_ok(bytes)
    } else {
        bytes.len() <= MAX_PORTRAIT_BYTES
            && parse_animated_portrait(bytes).is_some_and(|anim| picture_size_ok(anim.image))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerMsg {
    Welcome {
        client_id: u32,
        reconnect_token: u128,
        your_slot: Option<u8>,
        is_host: bool,
        room_id: String,
        config: RoomConfig,
        seats: Vec<LobbySeat>,
    },
    LobbyUpdate {
        host_slot: Option<u8>,
        config: RoomConfig,
        seats: Vec<LobbySeat>,
    },
    MatchStart(MatchStartInfo),
    TickBroadcast(TickFrame),
    StateSnapshot {
        tick: u64,
        state_bytes: Vec<u8>,
    },
    Pong {
        client_time_ms: u64,
        server_tick: u64,
    },
    Error {
        code: u16,
        message: String,
    },
    /// Portrait of the player in `slot`; empty means none. Only sent to clients that
    /// sent [`ClientMsg::SetPortrait`] first.
    Portrait {
        slot: u8,
        bytes: Vec<u8>,
    },
}

fn decode_mode(flags:u8)->Result<tank_core::MatchMode,NetError>{
    if flags & 0xc0 != 0 || (flags & 1 != 0 && flags & 0x18 != 0) {
        return Err(NetError::InvalidTag(flags));
    }
    tank_core::MatchMode::decode((flags>>3)&3).map_err(|_|NetError::InvalidTag(flags))
}
struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn new(cap: usize, tag: u8) -> Self {
        let mut buf = Vec::with_capacity(cap + 4);
        buf.extend_from_slice(&PROTOCOL_MAGIC);
        buf.push(NET_PROTOCOL_VERSION);
        buf.push(tag);
        Self { buf }
    }

    fn finish(self) -> Vec<u8> {
        self.buf
    }

    fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    fn bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }

    fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn opt_slot(&mut self, slot: Option<u8>) {
        self.u8(slot.unwrap_or(255));
    }

    fn str(&mut self, s: &str) {
        let bytes = s.as_bytes();
        let len = bytes.len().min(u16::MAX as usize);
        self.u16(len as u16);
        self.buf.extend_from_slice(&bytes[..len]);
    }

    fn room_config(&mut self, cfg: RoomConfig) {
        self.u8(cfg.max_tanks);
        self.u8(cfg.max_bullets);
        self.bool(cfg.use_smooth_collision);
        self.u8(cfg.crate_max);
        self.f64(cfg.crate_interval_mult);
        let flags = u8::from(cfg.brawl_mode)
            | (u8::from(cfg.large_maze) << 1)
            | (u8::from(cfg.team_2v2) << 2)
            | ((cfg.mode as u8) << 3) | (u8::from(cfg.spread_spawns)<<5);
        if flags & 0x38 != 0 {self.buf[2]=2;}
        self.u8(flags);
    }

    fn seats(&mut self, seats: &[LobbySeat]) {
        let n = seats.len().min(MAX_TANKS);
        self.u8(n as u8);
        for s in &seats[..n] {
            self.u8(s.slot);
            self.bool(s.occupied);
            self.bool(s.connected);
            self.u8(s.role as u8);
            self.bool(s.ready);
            self.str(&s.name);
            self.opt_slot(s.team);
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn open(bytes: &'a [u8]) -> Result<(u8, Self), NetError> {
        if bytes.len() < 4 {
            return Err(NetError::Truncated);
        }
        if bytes[0..2] != PROTOCOL_MAGIC {
            return Err(NetError::InvalidMagic);
        }
        if bytes[2] != NET_PROTOCOL_VERSION && bytes[2] != 2 {
            return Err(NetError::UnsupportedVersion(bytes[2]));
        }
        Ok((bytes[3], Self { bytes, pos: 4 }))
    }

    fn slice(&mut self, len: usize) -> Result<&'a [u8], NetError> {
        if self.bytes.len().saturating_sub(self.pos) < len {
            return Err(NetError::Truncated);
        }
        let out = &self.bytes[self.pos..self.pos + len];
        self.pos += len;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, NetError> {
        Ok(self.slice(1)?[0])
    }

    fn bool(&mut self) -> Result<bool, NetError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            v => Err(NetError::InvalidTag(v)),
        }
    }

    fn u16(&mut self) -> Result<u16, NetError> {
        let mut a = [0u8; 2];
        a.copy_from_slice(self.slice(2)?);
        Ok(u16::from_le_bytes(a))
    }

    fn u32(&mut self) -> Result<u32, NetError> {
        let mut a = [0u8; 4];
        a.copy_from_slice(self.slice(4)?);
        Ok(u32::from_le_bytes(a))
    }

    fn u64(&mut self) -> Result<u64, NetError> {
        let mut a = [0u8; 8];
        a.copy_from_slice(self.slice(8)?);
        Ok(u64::from_le_bytes(a))
    }

    fn token(&mut self) -> Result<u128, NetError> {
        let lo = self.u64()?; self.token_suffix(lo)
    }
    fn token_suffix(&mut self, lo: u64) -> Result<u128, NetError> {
        match self.remaining() { 0 => Ok(lo.into()), 8 => Ok((u128::from(self.u64()?)<<64)|u128::from(lo)), _ => Err(NetError::Truncated) }
    }
    fn f32(&mut self) -> Result<f32, NetError> {
        let mut a = [0u8; 4];
        a.copy_from_slice(self.slice(4)?);
        Ok(f32::from_le_bytes(a))
    }

    fn portrait(&mut self) -> Result<Vec<u8>, NetError> {
        let len = self.u32()? as usize;
        if len > MAX_PORTRAIT_BYTES {
            return Err(NetError::LimitExceeded("portrait"));
        }
        Ok(self.slice(len)?.to_vec())
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn f64(&mut self) -> Result<f64, NetError> {
        let mut a = [0u8; 8];
        a.copy_from_slice(self.slice(8)?);
        Ok(f64::from_le_bytes(a))
    }

    fn opt_slot(&mut self) -> Result<Option<u8>, NetError> {
        let v = self.u8()?;
        Ok((v != 255).then_some(v))
    }

    fn str(&mut self, max_len: usize) -> Result<String, NetError> {
        let len = usize::from(self.u16()?);
        if len > max_len {
            return Err(NetError::LimitExceeded("string"));
        }
        let raw = self.slice(len)?;
        std::str::from_utf8(raw)
            .map(str::to_string)
            .map_err(|_| NetError::InvalidUtf8)
    }

    fn room_config(&mut self) -> Result<RoomConfig, NetError> {
        let max_tanks = self.u8()?;
        let max_bullets = self.u8()?;
        let use_smooth_collision = self.bool()?;
        let crate_max = self.u8()?;
        let crate_interval_mult = self.f64()?;
        let flags = self.u8()?;
        Ok(RoomConfig {
            max_tanks,
            max_bullets,
            use_smooth_collision,
            crate_max,
            crate_interval_mult,
            mode: decode_mode(flags)?,
            brawl_mode: (flags & 1) != 0,
            spread_spawns: (flags & 32)!=0,
            large_maze: (flags & 2) != 0,
            team_2v2: (flags & 4) != 0,
        })
    }

    fn seats(&mut self) -> Result<Vec<LobbySeat>, NetError> {
        let n = usize::from(self.u8()?);
        if n > MAX_TANKS {
            return Err(NetError::LimitExceeded("seats"));
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(LobbySeat {
                slot: self.u8()?,
                occupied: self.bool()?,
                connected: self.bool()?,
                role: SeatRole::from_u8(self.u8()?)?,
                ready: self.bool()?,
                name: self.str(64)?,
                team: self.opt_slot()?,
            });
        }
        Ok(out)
    }
}

impl ClientMsg {
    fn decoded_input(tick: u64, raw: u8, client_checksum: Option<u64>) -> Self {
        if raw == RESET_HUMAN_INPUT_BYTE {
            Self::ResetHumanInput { tick }
        } else {
            Self::InputTick {
                tick,
                input_byte: raw & 0x1F,
                client_checksum,
            }
        }
    }
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::JoinRoom {
                room_id,
                player_name,
                role,
                reconnect_token,
            } => {
                let mut w = Writer::new(48, 1);
                w.str(room_id);
                w.str(player_name);
                w.u8(*role as u8);
                w.bool(reconnect_token.is_some());
                if let Some(tok) = *reconnect_token {
                    w.u64(tok as u64);
                    if tok >> 64 != 0 { w.u64((tok >> 64) as u64); }
                }
                w.finish()
            }
            Self::SetReady { ready } => {
                let mut w = Writer::new(4, 2);
                w.bool(*ready);
                w.finish()
            }
            Self::HostCommand(act) => {
                let mut w = Writer::new(24, 3);
                match *act {
                    HostAction::StartMatch { seed } => {
                        w.u8(0);
                        w.bool(seed.is_some());
                        if let Some(s) = seed {
                            w.u64(s);
                        }
                    }
                    HostAction::AddLaika => w.u8(1),
                    HostAction::RemoveLaika => w.u8(2),
                    HostAction::RestartRound => w.u8(3),
                    HostAction::SetConfig(cfg) => {
                        w.u8(4);
                        w.room_config(cfg);
                    }
                    HostAction::AddBot { bot_kind } => {
                        w.u8(5);
                        w.u8(bot_kind);
                    }
                    HostAction::SetTeams { len, teams } => {
                        let n = usize::from(len).min(8);
                        w.u8(6);
                        w.u8(n as u8);
                        for &t in &teams[..n] {
                            w.u8(t);
                        }
                    }
                    HostAction::StartMatchChecked {
                        seed,
                        expected_len,
                        expected_seats,
                    } => {
                        let n = usize::from(expected_len).min(MAX_PLAYERS);
                        w.u8(7);
                        w.bool(seed.is_some());
                        if let Some(s) = seed {
                            w.u64(s);
                        }
                        w.u8(n as u8);
                        for spec in &expected_seats[..n] {
                            w.u8(spec.slot);
                            w.u8(spec.role as u8);
                            w.opt_slot(spec.team);
                        }
                    }
                }
                w.finish()
            }
            Self::InputTick {
                tick,
                input_byte,
                client_checksum,
            } => {
                let mut w = Writer::new(24, 4);
                w.u64(*tick);
                w.u8(*input_byte & 0x1F);
                w.bool(client_checksum.is_some());
                if let Some(c) = *client_checksum {
                    w.u64(c);
                }
                w.finish()
            }
            Self::ResetHumanInput { tick } => {
                // Old servers mask the input byte to its five key bits, i.e. neutral.
                let mut w = Writer::new(24, 4);
                w.u64(*tick);
                w.u8(RESET_HUMAN_INPUT_BYTE);
                w.bool(false);
                w.finish()
            }
            Self::RequestSnapshot { from_tick } => {
                let mut w = Writer::new(12, 5);
                w.u64(*from_tick);
                w.finish()
            }
            Self::Ping { client_time_ms } => {
                let mut w = Writer::new(12, 6);
                w.u64(*client_time_ms);
                w.finish()
            }
            Self::SetPortrait { bytes } => {
                let len = bytes.len().min(MAX_PORTRAIT_BYTES);
                let mut w = Writer::new(8 + len, 7);
                w.u32(len as u32);
                w.buf.extend_from_slice(&bytes[..len]);
                w.finish()
            }
            Self::SetSeatPortrait { slot, bytes } => {
                let len = bytes.len().min(MAX_PORTRAIT_BYTES);
                let mut w = Writer::new(9 + len, 8);
                w.u8(*slot);
                w.u32(len as u32);
                w.buf.extend_from_slice(&bytes[..len]);
                w.finish()
            }
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, NetError> {
        let (tag, mut r) = Reader::open(bytes)?;
        match tag {
            1 => Ok(Self::JoinRoom {
                room_id: r.str(64)?,
                player_name: r.str(64)?,
                role: SeatRole::from_u8(r.u8()?)?,
                reconnect_token: if r.bool()? { Some(r.token()?) } else { None },
            }),
            2 => Ok(Self::SetReady { ready: r.bool()? }),
            3 => {
                let act = match r.u8()? {
                    0 => HostAction::StartMatch {
                        seed: if r.bool()? { Some(r.u64()?) } else { None },
                    },
                    1 => HostAction::AddLaika,
                    2 => HostAction::RemoveLaika,
                    3 => HostAction::RestartRound,
                    4 => HostAction::SetConfig(r.room_config()?),
                    5 => HostAction::AddBot { bot_kind: r.u8()? },
                    6 => {
                        let len = r.u8()?;
                        if usize::from(len) > 8 {
                            return Err(NetError::LimitExceeded("teams"));
                        }
                        let mut teams = [0u8; 8];
                        for slot in teams.iter_mut().take(usize::from(len)) {
                            *slot = r.u8()?;
                        }
                        HostAction::SetTeams { len, teams }
                    }
                    7 => {
                        let seed = if r.bool()? { Some(r.u64()?) } else { None };
                        let expected_len = r.u8()?;
                        if usize::from(expected_len) > MAX_PLAYERS {
                            return Err(NetError::LimitExceeded("expected_seats"));
                        }
                        let mut expected_seats = [ExpectedSeatSpec::default(); MAX_PLAYERS];
                        for entry in expected_seats.iter_mut().take(usize::from(expected_len)) {
                            let slot = r.u8()?;
                            if usize::from(slot) >= MAX_PLAYERS {
                                return Err(NetError::LimitExceeded("slot"));
                            }
                            let role = SeatRole::from_u8(r.u8()?)?;
                            let team_byte = r.u8()?;
                            let team = if team_byte == 0xFF {
                                None
                            } else if usize::from(team_byte) < MAX_PLAYERS {
                                Some(team_byte)
                            } else {
                                return Err(NetError::InvalidTag(team_byte));
                            };
                            *entry = ExpectedSeatSpec { slot, role, team };
                        }
                        HostAction::StartMatchChecked {
                            seed,
                            expected_len,
                            expected_seats,
                        }
                    }
                    v => return Err(NetError::InvalidTag(v)),
                };
                Ok(Self::HostCommand(act))
            }
            4 => {
                let tick = r.u64()?;
                let raw = r.u8()?;
                let checksum = if r.bool()? { Some(r.u64()?) } else { None };
                Ok(Self::decoded_input(tick, raw, checksum))
            }
            5 => Ok(Self::RequestSnapshot { from_tick: r.u64()? }),
            6 => Ok(Self::Ping {
                client_time_ms: r.u64()?,
            }),
            7 => Ok(Self::SetPortrait {
                bytes: r.portrait()?,
            }),
            8 => {
                let slot = r.u8()?;
                if usize::from(slot) >= MAX_TANKS {
                    return Err(NetError::LimitExceeded("portrait slot"));
                }
                Ok(Self::SetSeatPortrait { slot, bytes: r.portrait()? })
            }
            v => Err(NetError::InvalidTag(v)),
        }
    }
}

impl ServerMsg {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Welcome {
                client_id,
                reconnect_token,
                your_slot,
                is_host,
                room_id,
                config,
                seats,
            } => {
                let mut w = Writer::new(128, 1);
                w.u32(*client_id);
                w.u64(*reconnect_token as u64);
                w.opt_slot(*your_slot);
                w.bool(*is_host);
                w.str(room_id);
                w.room_config(*config);
                w.seats(seats);
                if reconnect_token >> 64 != 0 { w.u64((reconnect_token >> 64) as u64); }
                w.finish()
            }
            Self::LobbyUpdate {
                host_slot,
                config,
                seats,
            } => {
                let mut w = Writer::new(96, 2);
                w.opt_slot(*host_slot);
                w.room_config(*config);
                w.seats(seats);
                w.finish()
            }
            Self::MatchStart(info) => {
                let mut w = Writer::new(128, 3);
                w.u64(info.seed);
                w.u8(info.tank_count);
                w.bool(info.fixed_maze.is_some());
                if let Some(m) = info.fixed_maze {
                    w.u32(m.width);
                    w.u32(m.height);
                    w.bool(m.open_dead_ends);
                }
                w.u32(info.options.battle.max_bullets as u32);
                w.bool(info.options.battle.use_smooth_collision);
                w.u32(info.options.crates.max_crates() as u32);
                w.f64(info.options.crates.spawn_interval_multiplier());
                let n = info.seat_names.len().min(MAX_TANKS);
                w.u8(n as u8);
                for name in &info.seat_names[..n] {
                    w.str(name);
                }
                w.opt_slot(info.your_slot);
                let flags = u8::from(info.brawl_mode)
                    | (u8::from(info.spread_spawns) << 1)
                    | (u8::from(info.team_2v2) << 2) | ((info.mode as u8) << 3);
                if info.mode!=tank_core::MatchMode::Classic {w.buf[2]=2;}
                w.u8(flags);
                w.finish()
            }
            Self::TickBroadcast(frame) => {
                let mut w = Writer::new(24 + frame.inputs.len(), 4);
                w.u64(frame.tick);
                let n = frame.inputs.len().min(MAX_TANKS);
                w.u8(n as u8);
                for &b in &frame.inputs[..n] {
                    w.u8(b & 0x1F);
                }
                w.bool(frame.server_checksum.is_some());
                if let Some(c) = frame.server_checksum {
                    w.u64(c);
                }
                w.finish()
            }
            Self::StateSnapshot { tick, state_bytes } => {
                let mut w = Writer::new(16 + state_bytes.len(), 5);
                w.u64(*tick);
                w.u32(state_bytes.len() as u32);
                w.buf.extend_from_slice(state_bytes);
                w.finish()
            }
            Self::Pong {
                client_time_ms,
                server_tick,
            } => {
                let mut w = Writer::new(20, 6);
                w.u64(*client_time_ms);
                w.u64(*server_tick);
                w.finish()
            }
            Self::Error { code, message } => {
                let mut w = Writer::new(32 + message.len(), 7);
                w.u16(*code);
                w.str(message);
                w.finish()
            }
            Self::Portrait { slot, bytes } => {
                let len = bytes.len().min(MAX_PORTRAIT_BYTES);
                let mut w = Writer::new(8 + len, 8);
                w.u8(*slot);
                w.u32(len as u32);
                w.buf.extend_from_slice(&bytes[..len]);
                w.finish()
            }
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, NetError> {
        let (tag, mut r) = Reader::open(bytes)?;
        match tag {
            1 => {
                let client_id=r.u32()?; let low=r.u64()?;
                let your_slot=r.opt_slot()?; let is_host=r.bool()?; let room_id=r.str(64)?;
                let config=r.room_config()?; let seats=r.seats()?; let reconnect_token=r.token_suffix(low)?;
                Ok(Self::Welcome { client_id,reconnect_token,your_slot,is_host,room_id,config,seats })
            }
            2 => Ok(Self::LobbyUpdate {
                host_slot: r.opt_slot()?,
                config: r.room_config()?,
                seats: r.seats()?,
            }),
            3 => {
                let seed = r.u64()?;
                let tank_count = r.u8()?;
                let fixed_maze = if r.bool()? {
                    Some(MazeOptions {
                        width: r.u32()?,
                        height: r.u32()?,
                        open_dead_ends: r.bool()?,
                    })
                } else {
                    None
                };
                let battle = BattleSettings {
                    max_bullets: r.u32()? as usize,
                    use_smooth_collision: r.bool()?,
                };
                let crates = CrateSettings::new(r.u32()? as usize, r.f64()?);
                let name_cnt = usize::from(r.u8()?);
                if name_cnt > MAX_TANKS {
                    return Err(NetError::LimitExceeded("seat_names"));
                }
                let mut seat_names = Vec::with_capacity(name_cnt);
                for _ in 0..name_cnt {
                    seat_names.push(r.str(64)?);
                }
                let your_slot = r.opt_slot()?;
                let flags = r.u8()?;
                Ok(Self::MatchStart(MatchStartInfo {
                    seed,
                    tank_count,
                    fixed_maze,
                    options: battle.with_crates(crates),
                    seat_names,
                    your_slot,
                    mode: decode_mode(flags)?,
            brawl_mode: (flags & 1) != 0,
                    spread_spawns: (flags & 2) != 0,
                    team_2v2: (flags & 4) != 0,
                }))
            }
            4 => {
                let tick = r.u64()?;
                let n = usize::from(r.u8()?);
                if n > MAX_TANKS {
                    return Err(NetError::LimitExceeded("inputs"));
                }
                let inputs = r.slice(n)?.to_vec();
                let server_checksum = if r.bool()? { Some(r.u64()?) } else { None };
                Ok(Self::TickBroadcast(TickFrame {
                    tick,
                    inputs,
                    server_checksum,
                }))
            }
            5 => {
                let tick = r.u64()?;
                let len = r.u32()? as usize;
                if len > 2 * 1024 * 1024 {
                    return Err(NetError::LimitExceeded("state_bytes"));
                }
                let state_bytes = r.slice(len)?.to_vec();
                Ok(Self::StateSnapshot { tick, state_bytes })
            }
            6 => Ok(Self::Pong {
                client_time_ms: r.u64()?,
                server_tick: r.u64()?,
            }),
            7 => Ok(Self::Error {
                code: r.u16()?,
                message: r.str(256)?,
            }),
            8 => {
                let slot = r.u8()?;
                if usize::from(slot) >= MAX_TANKS {
                    return Err(NetError::LimitExceeded("slot"));
                }
                Ok(Self::Portrait {
                    slot,
                    bytes: r.portrait()?,
                })
            }
            v => Err(NetError::InvalidTag(v)),
        }
    }
}

/// 原版 4399 鼠标控制的可选联机同步载荷：
/// - `mode == 1`: 经典鼠标控制（`settingsUseNewMouseControl == false`），瞬转车体 + 遥控导弹瞬转瞄准；
/// - `mode == 2`: 新版鼠标控制（`settingsUseNewMouseControl == true`），车体走 5-bit 键位，仅遥控导弹瞬转瞄准。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseAimInput {
    pub mode: u8,
    pub x: f32,
    pub y: f32,
}

impl MouseAimInput {
    pub fn new(mode: u8, x: f64, y: f64) -> Option<Self> {
        if mode == 0 || mode > 2 || !x.is_finite() || !y.is_finite() {
            return None;
        }
        let xf = x as f32;
        let yf = y as f32;
        if !xf.is_finite() || !yf.is_finite() {
            return None;
        }
        Some(Self {
            mode,
            x: xf,
            y: yf,
        })
    }
}

/// 线缆兼容地编码 `ClientMsg::InputTick`：当 `mouse` 为 `None` 时与原版逐字节一致；
/// 启用鼠标时于帧尾附加 9 字节 `(mode: u8, x: f32, y: f32)`。
pub fn encode_client_input_with_mouse(
    tick: u64,
    input_byte: u8,
    client_checksum: Option<u64>,
    mouse: Option<MouseAimInput>,
) -> Vec<u8> {
    let mut bytes = ClientMsg::InputTick {
        tick,
        input_byte: input_byte & 0x1F,
        client_checksum,
    }
    .encode();
    if let Some(m) = mouse {
        if (m.mode == 1 || m.mode == 2) && m.x.is_finite() && m.y.is_finite() {
            bytes.push(m.mode);
            bytes.extend_from_slice(&m.x.to_le_bytes());
            bytes.extend_from_slice(&m.y.to_le_bytes());
        }
    }
    bytes
}

/// 解码 `ClientMsg`，并提取 `InputTick` 帧尾附带的可选鼠标目标坐标。
pub fn decode_client_msg_with_mouse(
    bytes: &[u8],
) -> Result<(ClientMsg, Option<MouseAimInput>), NetError> {
    let (tag, mut r) = Reader::open(bytes)?;
    if tag != 4 {
        return Ok((ClientMsg::decode(bytes)?, None));
    }
    let tick = r.u64()?;
    let raw = r.u8()?;
    let client_checksum = if r.bool()? { Some(r.u64()?) } else { None };
    let mouse = if r.remaining() >= 9 {
        let mode = r.u8()?;
        let x = r.f32()?;
        let y = r.f32()?;
        if (mode == 1 || mode == 2) && x.is_finite() && y.is_finite() {
            Some(MouseAimInput { mode, x, y })
        } else {
            None
        }
    } else {
        None
    };
    Ok((ClientMsg::decoded_input(tick, raw, client_checksum), mouse))
}

/// 线缆兼容地编码 `ServerMsg::TickBroadcast`：当全员均无鼠标瞄准时与原版逐字节一致；
/// 否则于帧尾附带 `mask: u16` 及每个置位槽位的 `(mode: u8, x: f32, y: f32)`。
pub fn encode_tick_broadcast_with_mouse(
    frame: &TickFrame,
    mouse_aims: &[Option<MouseAimInput>],
) -> Vec<u8> {
    let mut bytes = ServerMsg::TickBroadcast(frame.clone()).encode();
    let n = frame.inputs.len().min(MAX_TANKS).min(mouse_aims.len());
    let mut mask: u16 = 0;
    for (idx, item) in mouse_aims.iter().take(n).enumerate() {
        if let Some(m) = item {
            if (m.mode == 1 || m.mode == 2) && m.x.is_finite() && m.y.is_finite() {
                mask |= 1u16 << idx;
            }
        }
    }
    if mask != 0 {
        bytes.extend_from_slice(&mask.to_le_bytes());
        for (idx, item) in mouse_aims.iter().take(n).enumerate() {
            if (mask & (1u16 << idx)) != 0 {
                if let Some(m) = item {
                    bytes.push(m.mode);
                    bytes.extend_from_slice(&m.x.to_le_bytes());
                    bytes.extend_from_slice(&m.y.to_le_bytes());
                }
            }
        }
    }
    bytes
}

/// 解码 `ServerMsg`，并提取 `TickBroadcast` 的鼠标瞄准载荷。
pub fn decode_server_msg_with_mouse(
    bytes: &[u8],
) -> Result<(ServerMsg, Vec<Option<MouseAimInput>>), NetError> {
    let (tag, mut r) = Reader::open(bytes)?;
    if tag != 4 {
        return Ok((ServerMsg::decode(bytes)?, Vec::new()));
    }
    let tick = r.u64()?;
    let n = usize::from(r.u8()?);
    if n > MAX_TANKS {
        return Err(NetError::LimitExceeded("inputs"));
    }
    let inputs = r.slice(n)?.to_vec();
    let server_checksum = if r.bool()? { Some(r.u64()?) } else { None };
    let mut mouse_aims = Vec::new();
    if r.remaining() >= 2 {
        let mask = r.u16()?;
        if mask != 0 {
            mouse_aims = vec![None; n];
            for (idx, slot) in mouse_aims.iter_mut().enumerate().take(n) {
                if (mask & (1u16 << idx)) != 0 {
                    let mode = r.u8()?;
                    let x = r.f32()?;
                    let y = r.f32()?;
                    if (mode == 1 || mode == 2) && x.is_finite() && y.is_finite() {
                        *slot = Some(MouseAimInput { mode, x, y });
                    }
                }
            }
        }
    }
    Ok((
        ServerMsg::TickBroadcast(TickFrame {
            tick,
            inputs,
            server_checksum,
        }),
        mouse_aims,
    ))
}

/// 组队模式下的队内短消息同步条目（服务端仅向同队非发送者席位下发）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetTeamMsg {
    pub from: u8,
    pub tick: u64,
    pub text: String,
}

const RESET_HUMAN_INPUT_BYTE: u8 = 0x80;
// T13: bounded versioned display trailer. Not a second communication channel:
// participants' bot processes consume only visible events + filtered team_msgs.
const DISPLAY_TAG:u8=0x56;
pub fn append_display(bytes:&mut Vec<u8>,events:&[tank_core::DisplayEvent]) {
    if events.is_empty(){return;}
    bytes.push(DISPLAY_TAG);
    let count=events.len().min(2*MAX_TANKS);
    bytes.push(count as u8);
    for item in &events[..count]{ item.encode(bytes); }
}

fn read_display(r:&mut Reader<'_>,limit:usize)->Result<Vec<tank_core::DisplayEvent>,NetError> {
    if r.remaining()==0 || r.bytes[r.pos]!=DISPLAY_TAG {return Ok(vec![]);}
    let _=r.u8()?;
    let count=usize::from(r.u8()?);
    if count>limit || r.remaining()>tank_core::display::MAX_DISPLAY_BYTES{return Err(NetError::LimitExceeded("display"));}
    let mut raw=r.slice(r.remaining())?;
    let mut out=Vec::with_capacity(count);
    for _ in 0..count {
        out.push(tank_core::DisplayEvent::decode(&mut raw).ok_or(NetError::InvalidTag(DISPLAY_TAG))?);
    }
    if !raw.is_empty(){return Err(NetError::InvalidTag(DISPLAY_TAG));}
    Ok(out)
}

pub fn encode_bot_input(tick:u64,input:u8,checksum:Option<u64>,say:Option<&str>,
    thought:Option<&str>,info:Option<&tank_core::BotProfile>)->Vec<u8>{
    let mut out=encode_client_input_ext(tick,input,checksum,None,say);
    if thought.is_none() && info.is_none(){return out;}
    if say.and_then(tank_core::sanitize_team_msg).is_none(){
        out.extend_from_slice(&[0;9]);out.extend_from_slice(&[TEAM_COMMS_EXT_TAG,0,0]);
    }
    let mut events=vec![];
    if let Some(profile)=info {events.push(tank_core::DisplayEvent::Profile{slot:0,info:profile.clone()});}
    if let Some(raw)=thought {
        let text=tank_core::display::clean_label(raw,tank_core::display::THOUGHT_CHARS);
        let remaining=if text.is_empty(){0}else{tank_core::display::THOUGHT_TTL};
        events.push(tank_core::DisplayEvent::Thought{slot:0,text,remaining});
    }
    append_display(&mut out,&events);out
}

const TEAM_COMMS_EXT_TAG: u8 = 0x53; // 'S'

/// 线缆向后兼容地编码 `ClientMsg::InputTick`（支持可选鼠标坐标与可选队内发言 `say`）：
/// - 当 `say` 经 `tank_core::sanitize_team_msg` 规范化为空时，逐字节等价于 `encode_client_input_with_mouse`（0 额外开销）；
/// - 当 `say` 非空时，先写入基础 `InputTick` 与固定 9 字节鼠标块（无鼠标时写 `[0u8, 0.0f32, 0.0f32]`，确保旧版
///   `decode_client_msg_with_mouse` 仍解析为 `mouse == None`），随后写入 `0x53u8` + `u16` LE 长度 + UTF-8 字节。
pub fn encode_client_input_ext(
    tick: u64,
    input_byte: u8,
    client_checksum: Option<u64>,
    mouse: Option<MouseAimInput>,
    say: Option<&str>,
) -> Vec<u8> {
    let Some(clean) = say.and_then(tank_core::sanitize_team_msg) else {
        return encode_client_input_with_mouse(tick, input_byte, client_checksum, mouse);
    };
    let mut bytes = ClientMsg::InputTick {
        tick,
        input_byte: input_byte & 0x1F,
        client_checksum,
    }
    .encode();
    match mouse {
        Some(m) if (m.mode == 1 || m.mode == 2) && m.x.is_finite() && m.y.is_finite() => {
            bytes.push(m.mode);
            bytes.extend_from_slice(&m.x.to_le_bytes());
            bytes.extend_from_slice(&m.y.to_le_bytes());
        }
        _ => {
            bytes.push(0u8);
            bytes.extend_from_slice(&0.0f32.to_le_bytes());
            bytes.extend_from_slice(&0.0f32.to_le_bytes());
        }
    }
    let raw = clean.as_bytes();
    bytes.push(TEAM_COMMS_EXT_TAG);
    bytes.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    bytes.extend_from_slice(raw);
    bytes
}

/// 解码 `ClientMsg`，并提取 `InputTick` 帧尾附带的可选鼠标坐标与可选队内发言 `say`。
pub fn decode_client_msg_ext(
    bytes: &[u8],
) -> Result<(ClientMsg, Option<MouseAimInput>, Option<String>), NetError> {
    decode_client_display(bytes).map(|(msg,mouse,say,_)|(msg,mouse,say))
}
pub type ClientDisplay = (ClientMsg, Option<MouseAimInput>, Option<String>, Vec<tank_core::DisplayEvent>);
pub fn decode_client_display(bytes:&[u8])->Result<ClientDisplay,NetError>{
    let (tag, mut r) = Reader::open(bytes)?;
    if tag != 4 {
        return Ok((ClientMsg::decode(bytes)?, None, None, vec![]));
    }
    let tick = r.u64()?;
    let raw_input = r.u8()?;
    let client_checksum = if r.bool()? { Some(r.u64()?) } else { None };
    if raw_input == RESET_HUMAN_INPUT_BYTE {
        return Ok((ClientMsg::ResetHumanInput { tick }, None, None, vec![]));
    }
    let mouse = if r.remaining() > 0 {
        let mode = r.u8()?;
        let x = r.f32()?;
        let y = r.f32()?;
        if (mode == 1 || mode == 2) && x.is_finite() && y.is_finite() {
            Some(MouseAimInput { mode, x, y })
        } else {
            None
        }
    } else {
        None
    };
    let say = if r.remaining() > 0 {
        let ext_tag = r.u8()?;
        if ext_tag != TEAM_COMMS_EXT_TAG {
            return Err(NetError::InvalidTag(ext_tag));
        }
        let raw = r.str(tank_core::MAX_TEAM_MSG_BYTES)?;
        tank_core::sanitize_team_msg(&raw)
    } else {
        None
    };
    Ok((
        ClientMsg::decoded_input(tick, raw_input, client_checksum),
        mouse,
        say,
        read_display(&mut r,2)?,
    ))
}

/// 线缆向后兼容地编码 `ServerMsg::TickBroadcast`（支持可选鼠标段与队内消息段）：
/// - 当 `team_msgs` 经规范化过滤后为空时，逐字节等价于 `encode_tick_broadcast_with_mouse`（0 额外开销）；
/// - 当非空时，写入基础 `TickBroadcast` + `mouse_mask: u16`（全员无鼠标时写 `0u16`，使旧版
///   `decode_server_msg_with_mouse` 读完 `mask` 即平滑结束）+ 置位鼠标数据 + `0x53u8` + `count: u8` + 消息列表。
pub fn encode_tick_broadcast_ext(
    frame: &TickFrame,
    mouse_aims: &[Option<MouseAimInput>],
    team_msgs: &[NetTeamMsg],
) -> Vec<u8> {
    encode_tick_broadcast_with_receipt(frame, mouse_aims, team_msgs, None)
}

/// Sender-only confirmation is separate from team deliveries; older decoders skip the trailer.
pub fn encode_tick_broadcast_with_receipt(frame: &TickFrame, mouse_aims: &[Option<MouseAimInput>],
    team_msgs: &[NetTeamMsg], accepted_self: Option<&NetTeamMsg>) -> Vec<u8> {
    encode_tick_display(frame,mouse_aims,team_msgs,accepted_self,&[])
}

pub fn encode_tick_display(frame:&TickFrame,mouse_aims:&[Option<MouseAimInput>],
    team_msgs:&[NetTeamMsg],accepted_self:Option<&NetTeamMsg>,display:&[tank_core::DisplayEvent])->Vec<u8>{
    let receipt = accepted_self.and_then(|msg| tank_core::sanitize_team_msg(&msg.text).map(|s| (msg.from,s)));
    let cleaned: Vec<(u8, u64, String)> = team_msgs
        .iter()
        .filter_map(|m| {
            tank_core::sanitize_team_msg(&m.text).map(|clean| (m.from, m.tick, clean))
        })
        .take(MAX_TANKS)
        .collect();
    if cleaned.is_empty() && receipt.is_none() && display.is_empty() {
        return encode_tick_broadcast_with_mouse(frame, mouse_aims);
    }
    let mut bytes = ServerMsg::TickBroadcast(frame.clone()).encode();
    let n = frame.inputs.len().min(MAX_TANKS).min(mouse_aims.len());
    let mut mask: u16 = 0;
    for (idx, item) in mouse_aims.iter().take(n).enumerate() {
        if let Some(m) = item {
            if (m.mode == 1 || m.mode == 2) && m.x.is_finite() && m.y.is_finite() {
                mask |= 1u16 << idx;
            }
        }
    }
    bytes.extend_from_slice(&mask.to_le_bytes());
    if mask != 0 {
        for (idx, item) in mouse_aims.iter().take(n).enumerate() {
            if (mask & (1u16 << idx)) != 0 {
                if let Some(m) = item {
                    bytes.push(m.mode);
                    bytes.extend_from_slice(&m.x.to_le_bytes());
                    bytes.extend_from_slice(&m.y.to_le_bytes());
                }
            }
        }
    }
    bytes.push(TEAM_COMMS_EXT_TAG);
    bytes.push(cleaned.len() as u8);
    for (from, tick, clean) in &cleaned {
        let raw = clean.as_bytes();
        bytes.push(*from);
        bytes.extend_from_slice(&tick.to_le_bytes());
        bytes.extend_from_slice(&(raw.len() as u16).to_le_bytes());
        bytes.extend_from_slice(raw);
    }
    if let Some((from,text)) = receipt {
        bytes.push(0x54); bytes.push(from);
        bytes.extend_from_slice(&(text.len() as u16).to_le_bytes());
        bytes.extend_from_slice(text.as_bytes());
    }
    append_display(&mut bytes,display);
    bytes
}

/// 解码 `ServerMsg`，并提取 `TickBroadcast` 的鼠标瞄准载荷与队内短消息列表。
pub fn decode_server_msg_ext(bytes: &[u8]) -> Result<ServerMsgExt, NetError> {
    let (msg, aims, team, _) = decode_server_with_receipt(bytes)?;
    Ok((msg, aims, team))
}

/// `ServerMsg` plus per-seat mouse aim and team messages.
pub type ServerMsgExt = (ServerMsg, Vec<Option<MouseAimInput>>, Vec<NetTeamMsg>);
pub type ServerWithReceipt = (ServerMsg, Vec<Option<MouseAimInput>>, Vec<NetTeamMsg>, Option<NetTeamMsg>);
pub fn decode_server_with_receipt(bytes: &[u8]) -> Result<ServerWithReceipt,NetError> {
    decode_server_display(bytes).map(|(msg,aims,team,receipt,_)|(msg,aims,team,receipt))
}
pub type ServerDisplay=(ServerMsg,Vec<Option<MouseAimInput>>,Vec<NetTeamMsg>,Option<NetTeamMsg>,Vec<tank_core::DisplayEvent>);
pub fn decode_server_display(bytes:&[u8])->Result<ServerDisplay,NetError>{
    let (tag, mut r) = Reader::open(bytes)?;
    if tag != 4 {
        let msg=ServerMsg::decode(bytes)?;
        let display=if let ServerMsg::StateSnapshot{ref state_bytes,..}=msg {
            let _=r.slice(12+state_bytes.len())?;
            if r.remaining()>=9 && r.bytes[r.pos]==SNAPSHOT_BRAWL_EXT_TAG {let _=r.slice(9)?;}
            read_display(&mut r,2*MAX_TANKS)?
        } else {vec![]};
        return Ok((msg, Vec::new(), Vec::new(), None,display));
    }
    let tick = r.u64()?;
    let n = usize::from(r.u8()?);
    if n > MAX_TANKS {
        return Err(NetError::LimitExceeded("inputs"));
    }
    let inputs = r.slice(n)?.to_vec();
    let server_checksum = if r.bool()? { Some(r.u64()?) } else { None };
    let mut mouse_aims = Vec::new();
    if r.remaining() > 0 {
        let mask = r.u16()?;
        if mask != 0 {
            mouse_aims = vec![None; n];
            for (idx, slot) in mouse_aims.iter_mut().enumerate().take(n) {
                if (mask & (1u16 << idx)) != 0 {
                    let mode = r.u8()?;
                    let x = r.f32()?;
                    let y = r.f32()?;
                    if (mode == 1 || mode == 2) && x.is_finite() && y.is_finite() {
                        *slot = Some(MouseAimInput { mode, x, y });
                    }
                }
            }
        }
    }
    let mut team_msgs = Vec::new();
    let mut receipt = None;
    if r.remaining() > 0 {
        let ext_tag = r.u8()?;
        if ext_tag == TEAM_COMMS_EXT_TAG {
            let count = usize::from(r.u8()?);
            if count > MAX_TANKS {
                return Err(NetError::LimitExceeded("team_msgs"));
            }
            team_msgs.reserve(count);
            for _ in 0..count {
                let from = r.u8()?;
                let msg_tick = r.u64()?;
                let raw = r.str(tank_core::MAX_TEAM_MSG_BYTES)?;
                if let Some(clean) = tank_core::sanitize_team_msg(&raw) {
                    team_msgs.push(NetTeamMsg {
                        from,
                        tick: msg_tick,
                        text: clean,
                    });
                }
            }
            if r.remaining() > 0 && r.bytes[r.pos] == 0x54 {
                let _=r.u8()?;
                let from=r.u8()?;
                let raw=r.str(tank_core::MAX_TEAM_MSG_BYTES)?;
                receipt=tank_core::sanitize_team_msg(&raw).map(|text| NetTeamMsg{ from,tick,text });
            }
        }
    }
    Ok((ServerMsg::TickBroadcast(TickFrame { tick, inputs, server_checksum }), mouse_aims, team_msgs, receipt, read_display(&mut r,2*MAX_TANKS)?))
}

/// 线缆向后兼容地编码 `ServerMsg::StateSnapshot`：当 `next_brawl_crate_tick` 为 `None` 时
/// 与基础 `StateSnapshot` 逐字节一致；为 `Some(due)` 时于帧尾附加 `SNAPSHOT_BRAWL_EXT_TAG` (`0x42`, 1 B) + `due` (8 B LE)。
pub fn encode_state_snapshot_ext(
    tick: u64,
    state_bytes: Vec<u8>,
    next_brawl_crate_tick: Option<u64>,
) -> Vec<u8> {
    let mut bytes = ServerMsg::StateSnapshot { tick, state_bytes }.encode();
    if let Some(due) = next_brawl_crate_tick {
        bytes.push(SNAPSHOT_BRAWL_EXT_TAG);
        bytes.extend_from_slice(&due.to_le_bytes());
    }
    bytes
}

/// 从 `ServerMsg::StateSnapshot` 原始网络帧尾部提取可选的乱斗下次刷箱 tick（不存在或非快照帧返回 `None`）。
pub fn decode_state_snapshot_brawl_due(raw: &[u8]) -> Option<u64> {
    let (tag, mut r) = Reader::open(raw).ok()?;
    if tag != 5 {
        return None;
    }
    let _tick = r.u64().ok()?;
    let len = r.u32().ok()? as usize;
    if len > 2 * 1024 * 1024 {
        return None;
    }
    let _ = r.slice(len).ok()?;
    if r.remaining() >= 9 && r.u8().ok()? == SNAPSHOT_BRAWL_EXT_TAG {
        r.u64().ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::TankInput;

    #[test]
    fn reconnect_credentials_roundtrip_legacy_and_full_width() {
        for n in [9u128, 1u128<<98|23, u128::MAX] {
            let join=ClientMsg::JoinRoom { room_id:"unit".into(), player_name:"P1".into(), role:SeatRole::Human, reconnect_token:Some(n) };
            assert_eq!(ClientMsg::decode(&join.encode()).unwrap(),join);
        }
    }
    #[test]
    fn explicit_reset_roundtrips_all_decoders_and_has_zero_legacy_key_bits() {
        let msg = ClientMsg::ResetHumanInput { tick: 12 };
        let wire = msg.encode();
        let legacy_wire = ClientMsg::InputTick {
            tick: 12,
            input_byte: 0,
            client_checksum: None,
        }
        .encode();
        let mut differences = wire.iter().zip(&legacy_wire).filter(|(a, b)| a != b);
        assert_eq!(wire.len(), legacy_wire.len());
        assert_eq!(differences.next(), Some((&RESET_HUMAN_INPUT_BYTE, &0u8)));
        assert!(differences.next().is_none());
        assert_eq!(RESET_HUMAN_INPUT_BYTE & 0x1f, 0);
        assert_eq!(ClientMsg::decode(&wire).unwrap(), msg);
        assert_eq!(
            decode_client_msg_with_mouse(&wire).unwrap(),
            (msg.clone(), None)
        );
        assert_eq!(decode_client_msg_ext(&wire).unwrap(), (msg, None, None));
    }

    #[test]
    fn pure_4399_net_messages_round_trip_and_stay_compact() {
        let inp = TankInput {
            forward: true,
            backward: false,
            left: true,
            right: false,
            fire: true,
        };
        assert_eq!(decode_input_byte(encode_input_byte(inp)), inp);

        let clients = [
            ClientMsg::JoinRoom {
                room_id: "room4399".into(),
                player_name: "P1".into(),
                role: SeatRole::Human,
                reconnect_token: Some(0x1234_5678_9abc_def0),
            },
            ClientMsg::SetReady { ready: true },
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(42) }),
            ClientMsg::HostCommand(HostAction::AddLaika),
            ClientMsg::HostCommand(HostAction::RemoveLaika),
            ClientMsg::HostCommand(HostAction::RestartRound),
            ClientMsg::HostCommand(HostAction::SetConfig(RoomConfig {
                brawl_mode: true,
                large_maze: true,
                team_2v2: true,
                ..RoomConfig::default()
            })),
            ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 0 }),
            ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 1 }),
            ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 2 }),
            ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 3 }),
            ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 4 }),
            ClientMsg::InputTick {
                tick: 125,
                input_byte: encode_input_byte(inp),
                client_checksum: Some(0xdead_beef_cafe_babe),
            },
            ClientMsg::RequestSnapshot { from_tick: 100 },
            ClientMsg::Ping {
                client_time_ms: 99999,
            },
        ];
        for m in &clients {
            let enc = m.encode();
            assert_eq!(ClientMsg::decode(&enc).unwrap(), *m);
        }

        let tick_msg = ServerMsg::TickBroadcast(TickFrame {
            tick: 50,
            inputs: vec![1, 5, 16, 0],
            server_checksum: None,
        });
        let tick_bytes = tick_msg.encode();
        assert!(
            tick_bytes.len() <= 24,
            "4P tick broadcast must stay ultra-compact, got {} B",
            tick_bytes.len()
        );
        assert_eq!(ServerMsg::decode(&tick_bytes).unwrap(), tick_msg);

        let servers = [
            ServerMsg::Welcome {
                client_id: 7,
                reconnect_token: 424242,
                your_slot: Some(0),
                is_host: true,
                room_id: "room4399".into(),
                config: RoomConfig::default(),
                seats: vec![LobbySeat {
                    slot: 0,
                    occupied: true,
                    connected: true,
                    role: SeatRole::Human,
                    ready: true,
                    name: "P1".into(),
                    team: Some(0),
                }],
            },
            ServerMsg::LobbyUpdate {
                host_slot: Some(0),
                config: RoomConfig::default(),
                seats: vec![],
            },
            ServerMsg::MatchStart(MatchStartInfo {
                seed: 2026,
                tank_count: 3,
                fixed_maze: Some(MazeOptions::default()),
                options: RoomConfig::default().to_battle_options(),
                seat_names: vec!["P1".into(), "P2".into(), "Laika".into()],
                your_slot: Some(1),
                mode: tank_core::MatchMode::Classic, brawl_mode: true,
                spread_spawns: true,
                team_2v2: false,
            }),
            ServerMsg::StateSnapshot {
                tick: 50,
                state_bytes: vec![1, 2, 3, 4],
            },
            ServerMsg::Pong {
                client_time_ms: 123,
                server_tick: 50,
            },
            ServerMsg::Error {
                code: 403,
                message: "only host".into(),
            },
        ];
        for m in &servers {
            let enc = m.encode();
            assert_eq!(ServerMsg::decode(&enc).unwrap(), *m);
        }
    }

    #[test]
    fn mouse_aim_wire_round_trips_and_stays_zero_overhead_when_absent() {
        let plain_in = encode_client_input_with_mouse(12, 0x11, Some(99), None);
        assert_eq!(
            plain_in,
            ClientMsg::InputTick {
                tick: 12,
                input_byte: 0x11,
                client_checksum: Some(99),
            }
            .encode()
        );
        let (msg_plain, mouse_plain) = decode_client_msg_with_mouse(&plain_in).unwrap();
        assert_eq!(mouse_plain, None);
        assert!(matches!(msg_plain, ClientMsg::InputTick { tick: 12, .. }));

        let aim = MouseAimInput::new(1, 321.5, 198.25).unwrap();
        let ext_in = encode_client_input_with_mouse(13, 0x10, None, Some(aim));
        // Backward-compatible with legacy ClientMsg::decode
        assert_eq!(
            ClientMsg::decode(&ext_in).unwrap(),
            ClientMsg::InputTick {
                tick: 13,
                input_byte: 0x10,
                client_checksum: None,
            }
        );
        let (msg_ext, mouse_ext) = decode_client_msg_with_mouse(&ext_in).unwrap();
        assert_eq!(mouse_ext, Some(aim));
        assert!(matches!(msg_ext, ClientMsg::InputTick { tick: 13, .. }));

        let frame = TickFrame {
            tick: 77,
            inputs: vec![0x10, 0x01, 0x00],
            server_checksum: Some(0xABCD),
        };
        let plain_tb = encode_tick_broadcast_with_mouse(&frame, &[None, None, None]);
        assert_eq!(plain_tb, ServerMsg::TickBroadcast(frame.clone()).encode());

        let aims = vec![Some(aim), None, MouseAimInput::new(2, 100.0, 200.0)];
        let ext_tb = encode_tick_broadcast_with_mouse(&frame, &aims);
        assert_eq!(
            ServerMsg::decode(&ext_tb).unwrap(),
            ServerMsg::TickBroadcast(frame.clone())
        );
        let (s_msg, s_aims) = decode_server_msg_with_mouse(&ext_tb).unwrap();
        assert_eq!(s_msg, ServerMsg::TickBroadcast(frame));
        assert_eq!(s_aims, aims);
    }

    #[test]
    fn team_comms_ext_wire_is_zero_overhead_when_absent_and_cross_compatible_with_legacy_decoders() {
        // 1. Client InputTick: absent or whitespace-only `say` adds 0 extra bytes.
        let base_in = ClientMsg::InputTick {
            tick: 42,
            input_byte: 0x15,
            client_checksum: Some(0x1234),
        };
        let enc_none = encode_client_input_ext(42, 0x15, Some(0x1234), None, None);
        let enc_blank = encode_client_input_ext(42, 0x15, Some(0x1234), None, Some("  \r\n\0 "));
        assert_eq!(enc_none, base_in.encode());
        assert_eq!(enc_blank, base_in.encode());
        assert_eq!(
            decode_client_msg_ext(&enc_none).unwrap(),
            (base_in.clone(), None, None)
        );

        // 2. Client InputTick with `say` (both without mouse and with mouse) works across ALL decoders.
        let enc_say_no_mouse =
            encode_client_input_ext(42, 0x15, Some(0x1234), None, Some("  集火左路\n冲!  "));
        assert_eq!(ClientMsg::decode(&enc_say_no_mouse).unwrap(), base_in);
        assert_eq!(
            decode_client_msg_with_mouse(&enc_say_no_mouse).unwrap(),
            (base_in.clone(), None)
        );
        assert_eq!(
            decode_client_msg_ext(&enc_say_no_mouse).unwrap(),
            (base_in.clone(), None, Some("集火左路 冲!".to_string()))
        );

        let aim = MouseAimInput::new(1, 250.0, 180.5).unwrap();
        let enc_say_with_mouse =
            encode_client_input_ext(42, 0x15, Some(0x1234), Some(aim), Some("cover me"));
        assert_eq!(ClientMsg::decode(&enc_say_with_mouse).unwrap(), base_in);
        assert_eq!(
            decode_client_msg_with_mouse(&enc_say_with_mouse).unwrap(),
            (base_in.clone(), Some(aim))
        );
        assert_eq!(
            decode_client_msg_ext(&enc_say_with_mouse).unwrap(),
            (base_in, Some(aim), Some("cover me".to_string()))
        );

        // Non-InputTick messages pass smoothly through decode_client_msg_ext.
        let ping = ClientMsg::Ping {
            client_time_ms: 777,
        };
        assert_eq!(
            decode_client_msg_ext(&ping.encode()).unwrap(),
            (ping, None, None)
        );

        // 3. Server TickBroadcast: empty/blank `team_msgs` adds 0 extra bytes.
        let frame = TickFrame {
            tick: 99,
            inputs: vec![0x01, 0x02, 0x10, 0x00],
            server_checksum: Some(0xCAFE),
        };
        let tb_expected = ServerMsg::TickBroadcast(frame.clone());
        let tb_plain = encode_tick_broadcast_ext(&frame, &[None, None, None, None], &[]);
        assert_eq!(tb_plain, tb_expected.encode());
        assert_eq!(
            decode_server_msg_ext(&tb_plain).unwrap(),
            (tb_expected.clone(), Vec::new(), Vec::new())
        );

        // 4. Server TickBroadcast with `team_msgs` (no mouse & with mouse) cross-decodes in WASM/legacy decoders.
        let msgs = vec![
            NetTeamMsg {
                from: 0,
                tick: 98,
                text: "  take crate\r\ntop ".to_string(),
            },
            NetTeamMsg {
                from: 1,
                tick: 98,
                text: "   ".to_string(), // filtered out
            },
        ];
        let expected_msgs = vec![NetTeamMsg {
            from: 0,
            tick: 98,
            text: "take crate  top".to_string(),
        }];

        let tb_no_mouse = encode_tick_broadcast_ext(&frame, &[None, None, None, None], &msgs);
        assert_eq!(ServerMsg::decode(&tb_no_mouse).unwrap(), tb_expected);
        assert_eq!(
            decode_server_msg_with_mouse(&tb_no_mouse).unwrap(),
            (tb_expected.clone(), Vec::new())
        );
        assert_eq!(
            decode_server_msg_ext(&tb_no_mouse).unwrap(),
            (tb_expected.clone(), Vec::new(), expected_msgs.clone())
        );

        let aims4 = vec![None, Some(aim), None, MouseAimInput::new(2, 88.0, 66.0)];
        let tb_with_mouse = encode_tick_broadcast_ext(&frame, &aims4, &msgs);
        assert_eq!(ServerMsg::decode(&tb_with_mouse).unwrap(), tb_expected);
        assert_eq!(
            decode_server_msg_with_mouse(&tb_with_mouse).unwrap(),
            (tb_expected.clone(), aims4.clone())
        );
        assert_eq!(
            decode_server_msg_ext(&tb_with_mouse).unwrap(),
            (tb_expected, aims4, expected_msgs)
        );
    }

    #[test]
    fn state_snapshot_brawl_due_trailer_is_backward_compatible_and_zero_overhead_when_absent() {
        let base_msg = ServerMsg::StateSnapshot {
            tick: 425,
            state_bytes: vec![0xDE, 0xAD, 0xBE, 0xEF, 0x42],
        };
        let plain = encode_state_snapshot_ext(425, vec![0xDE, 0xAD, 0xBE, 0xEF, 0x42], None);
        assert_eq!(plain, base_msg.encode());
        assert_eq!(decode_state_snapshot_brawl_due(&plain), None);
        assert_eq!(ServerMsg::decode(&plain).unwrap(), base_msg);
        assert_eq!(
            decode_server_msg_ext(&plain).unwrap(),
            (base_msg.clone(), Vec::new(), Vec::new())
        );

        let with_due =
            encode_state_snapshot_ext(425, vec![0xDE, 0xAD, 0xBE, 0xEF, 0x42], Some(475));
        assert_eq!(with_due.len(), plain.len() + 9);
        assert_eq!(decode_state_snapshot_brawl_due(&with_due), Some(475));
        assert_eq!(ServerMsg::decode(&with_due).unwrap(), base_msg);
        assert_eq!(
            decode_server_msg_with_mouse(&with_due).unwrap(),
            (base_msg.clone(), Vec::new())
        );
        assert_eq!(
            decode_server_msg_ext(&with_due).unwrap(),
            (base_msg, Vec::new(), Vec::new())
        );

        // Non-snapshot frames and unknown extension tags return None / do not break decode_server_msg_ext.
        let pong_raw = ServerMsg::Pong {
            client_time_ms: 10,
            server_tick: 20,
        }
        .encode();
        assert_eq!(decode_state_snapshot_brawl_due(&pong_raw), None);

        let mut unknown_snap_ext = plain;
        unknown_snap_ext.push(0x99);
        unknown_snap_ext.extend_from_slice(&123u64.to_le_bytes());
        assert_eq!(decode_state_snapshot_brawl_due(&unknown_snap_ext), None);

        let tb = ServerMsg::TickBroadcast(TickFrame {
            tick: 10,
            inputs: vec![1, 2],
            server_checksum: None,
        });
        let mut tb_unknown_ext = tb.encode();
        tb_unknown_ext.extend_from_slice(&0u16.to_le_bytes()); // mouse mask = 0
        tb_unknown_ext.push(SNAPSHOT_BRAWL_EXT_TAG);
        tb_unknown_ext.extend_from_slice(&500u64.to_le_bytes());
        assert_eq!(
            decode_server_msg_ext(&tb_unknown_ext).unwrap(),
            (tb, Vec::new(), Vec::new())
        );
    }

    #[test]
    fn host_action_start_match_checked_roundtrips_and_rejects_out_of_bounds_wire_fields() {
        let mut expected_seats = [ExpectedSeatSpec::default(); MAX_PLAYERS];
        expected_seats[0] = ExpectedSeatSpec {
            slot: 0,
            role: SeatRole::Human,
            team: Some(0),
        };
        expected_seats[1] = ExpectedSeatSpec {
            slot: 1,
            role: SeatRole::BotBridge,
            team: Some(0),
        };
        expected_seats[2] = ExpectedSeatSpec {
            slot: 2,
            role: SeatRole::ServerLaika,
            team: Some(1),
        };
        expected_seats[3] = ExpectedSeatSpec {
            slot: 3,
            role: SeatRole::Human,
            team: None,
        };

        for seed in [None, Some(0x4399_2026_u64)] {
            let msg = ClientMsg::HostCommand(HostAction::StartMatchChecked {
                seed,
                expected_len: 4,
                expected_seats,
            });
            let wire = msg.encode();
            assert_eq!(ClientMsg::decode(&wire).unwrap(), msg);
            assert_eq!(
                decode_client_msg_ext(&wire).unwrap(),
                (msg, None, None)
            );
        }

        // Legacy sub-tag 0 `StartMatch` remains byte-identical.
        let legacy = ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(77) });
        let legacy_wire = legacy.encode();
        assert_eq!(legacy_wire[4], 0);
        assert_eq!(ClientMsg::decode(&legacy_wire).unwrap(), legacy);

        // Bounds validation on sub-tag 7:
        // Base layout without seed: [b'T', b'T', 1, 3, 7, 0(has_seed), expected_len, (slot, role, team)...]
        let valid_1 = ClientMsg::HostCommand(HostAction::StartMatchChecked {
            seed: None,
            expected_len: 1,
            expected_seats: {
                let mut arr = [ExpectedSeatSpec::default(); MAX_PLAYERS];
                arr[0] = ExpectedSeatSpec {
                    slot: 7,
                    role: SeatRole::Human,
                    team: Some(7),
                };
                arr
            },
        })
        .encode();
        assert!(ClientMsg::decode(&valid_1).is_ok());

        // 1) expected_len > MAX_PLAYERS (9 > 8) -> rejected
        let mut bad_len = vec![b'T', b'T', NET_PROTOCOL_VERSION, 3, 7, 0, (MAX_PLAYERS as u8) + 1];
        for i in 0..9u8 {
            bad_len.extend_from_slice(&[i % 8, 0, 0xFF]);
        }
        assert!(matches!(
            ClientMsg::decode(&bad_len),
            Err(NetError::LimitExceeded("expected_seats"))
        ));

        // 2) slot >= MAX_PLAYERS (8) -> rejected
        let mut bad_slot = valid_1.clone();
        bad_slot[7] = MAX_PLAYERS as u8;
        assert!(matches!(
            ClientMsg::decode(&bad_slot),
            Err(NetError::LimitExceeded("slot"))
        ));

        // 3) invalid role byte (4) -> rejected
        let mut bad_role = valid_1.clone();
        bad_role[8] = 4;
        assert!(matches!(
            ClientMsg::decode(&bad_role),
            Err(NetError::InvalidTag(4))
        ));

        // 4) invalid team_byte (8 and 0xFE; only 0..8 or 0xFF allowed) -> rejected
        for invalid_team in [8u8, 0xFE] {
            let mut bad_team = valid_1.clone();
            bad_team[9] = invalid_team;
            assert!(matches!(
                ClientMsg::decode(&bad_team),
                Err(NetError::InvalidTag(t)) if t == invalid_team
            ));
        }
    }
}

#[cfg(test)]
mod display_tests {
    use super::*;
    use tank_core::{BotProfile,DisplayEvent};
    #[test]
    fn t13_display_trailer_does_not_alias_chat_mouse_or_legacy_brawl(){
        let info=BotProfile::new("bot","author","v1","#abcdef");
        for say in [None,Some("hi")]{
            let raw=encode_bot_input(8,4,Some(90),say,Some("一二三四五六七八九"),Some(&info));
            let (m,mouse,got,events)=decode_client_display(&raw).unwrap();
            assert_eq!(got.as_deref(),say);assert_eq!(mouse,None);
            assert_eq!(decode_client_msg_ext(&raw).unwrap().0,m);
            assert!(matches!(&events[1],DisplayEvent::Thought{text,..} if text=="一二三四五六七八"));
            assert!(decode_client_display(&raw[..raw.len()-1]).is_err());
            let frame=TickFrame{tick:9,inputs:vec![4,0],server_checksum:Some(91)};
            let msgs:Vec<_>=say.map(|s|NetTeamMsg{from:0,tick:8,text:s.into()}).into_iter().collect();
            let packet=encode_tick_display(&frame,&[],&msgs,msgs.first(),&events);
            let (m,_,chat,own,status)=decode_server_display(&packet).unwrap();
            assert_eq!(m,ServerMsg::TickBroadcast(frame));
            assert_eq!(status,events);assert_eq!(chat,msgs);assert_eq!(own.is_some(),say.is_some());
            assert_eq!(decode_server_msg_ext(&packet).unwrap().2,msgs);
            let mut snap=encode_state_snapshot_ext(9,vec![1,2,3],Some(10));
            append_display(&mut snap,&events);
            assert_eq!(decode_server_display(&snap).unwrap().4,events);
            assert_eq!(decode_state_snapshot_brawl_due(&snap),Some(10));
        }
    }

    #[test]
    fn animated_portraits_parse_and_respect_their_limits() {
        let jpeg = stand_in_jpeg(144, 576, 9);
        let file = encode_animated_portrait(144, 192, &[100, 250, 100], &jpeg).unwrap();
        let anim = parse_animated_portrait(&file).unwrap();
        assert_eq!((anim.frame_w, anim.frame_h), (144, 192));
        assert_eq!(anim.delays_ms, [100, 250, 100]);
        assert_eq!(anim.image, jpeg);
        assert_eq!(&file[anim.image_offset..], jpeg);
        assert!(looks_like_portrait_image(&file) && portrait_bytes_ok(&file));
        // One frame, too many frames, a bad delay or a non-picture body are refused.
        assert!(encode_animated_portrait(144, 192, &[100], &jpeg).is_none());
        assert!(encode_animated_portrait(144, 192, &[100; MAX_PORTRAIT_FRAMES + 1], &jpeg).is_none());
        assert!(encode_animated_portrait(144, 192, &[10, 100], &jpeg).is_none());
        assert!(encode_animated_portrait(144, 192, &[100, 100], b"<svg/>").is_none());
        assert!(encode_animated_portrait(0, 192, &[100, 100], &jpeg).is_none());
        // A still picture keeps the smaller cap; an animated one may use the larger.
        let mut still = jpeg.to_vec();
        still.resize(MAX_STILL_PORTRAIT_BYTES + 1, 0);
        assert!(!portrait_bytes_ok(&still));
        let mut big = encode_animated_portrait(144, 192, &[100, 100], &still).unwrap();
        assert!(portrait_bytes_ok(&big));
        big.resize(MAX_PORTRAIT_BYTES + 1, 0);
        assert!(!portrait_bytes_ok(&big));
        assert!(parse_animated_portrait(&file[..9]).is_none());
        // A well-formed animated file whose sheet claims a huge picture is refused.
        let bomb = encode_animated_portrait(144, 192, &[100, 100], &stand_in_jpeg(144, 60_000, 9)).unwrap();
        assert!(looks_like_portrait_image(&bomb) && !portrait_bytes_ok(&bomb));
    }

    #[test]
    fn portraits_must_state_a_picture_size_the_shell_can_decode() {
        assert_eq!(picture_size(&stand_in_jpeg(144, 192, 1)), Some((144, 192)));
        // JPEG: APP segments and fill bytes before the frame header are skipped.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0xAA, 0xBB, 0xFF, 0xFF];
        jpeg.extend_from_slice(&stand_in_jpeg(300, 400, 2)[3..]);
        assert_eq!(picture_size(&jpeg), Some((300, 400)));
        // A progressive frame (SOF2) counts; a scan before any frame header does not.
        let mut progressive = stand_in_jpeg(10, 20, 3);
        progressive[3] = 0xC2;
        assert_eq!(picture_size(&progressive), Some((10, 20)));
        assert_eq!(picture_size(&[0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x08, 1, 2, 3, 4, 5, 6]), None);
        assert_eq!(picture_size(&[0xFF, 0xD8, 0xFF, 0xE0, 9]), None);
        // PNG reads its IHDR chunk.
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&144u32.to_be_bytes());
        png.extend_from_slice(&2304u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        assert_eq!(picture_size(&png), Some((144, 2304)));
        assert!(portrait_bytes_ok(&png));
        let mut huge_png = png.clone();
        huge_png[16..20].copy_from_slice(&30_000u32.to_be_bytes());
        huge_png[20..24].copy_from_slice(&30_000u32.to_be_bytes());
        assert!(!portrait_bytes_ok(&huge_png));
        // WebP: lossy, lossless and extended headers.
        let webp = |chunk: &[u8; 4], data: &[u8]| {
            let mut out = b"RIFF\0\0\0\0WEBP".to_vec();
            out.extend_from_slice(chunk);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
            out
        };
        let lossy = webp(b"VP8 ", &[0, 0, 0, 0x9D, 0x01, 0x2A, 144, 0, 192, 0]);
        assert_eq!(picture_size(&lossy), Some((144, 192)));
        let bits: u32 = (144 - 1) | ((192 - 1) << 14);
        let mut lossless_data = vec![0x2F];
        lossless_data.extend_from_slice(&bits.to_le_bytes());
        assert_eq!(picture_size(&webp(b"VP8L", &lossless_data)), Some((144, 192)));
        let extended = webp(b"VP8X", &[0x02, 0, 0, 0, 143, 0, 0, 0xFF, 0x08, 0]);
        assert_eq!(picture_size(&extended), Some((144, 2304)));
        assert!(portrait_bytes_ok(&extended));
        let wide = webp(b"VP8X", &[0, 0, 0, 0, 0xFF, 0xFF, 0x00, 0, 0, 0]);
        assert_eq!(picture_size(&wide), Some((65_536, 1)));
        assert!(!portrait_bytes_ok(&wide));
        // Sides and pixel count are both capped; zero sides are refused.
        assert!(portrait_bytes_ok(&stand_in_jpeg(2048, 2048, 4)));
        assert!(!portrait_bytes_ok(&stand_in_jpeg(2049, 2048, 4)));
        assert!(!portrait_bytes_ok(&stand_in_jpeg(4097, 10, 4)));
        assert!(!portrait_bytes_ok(&stand_in_jpeg(0, 192, 4)));
        assert!(!portrait_bytes_ok(&stand_in_jpeg(u16::MAX, u16::MAX, 4)));
        // A picture with no readable size is refused, though it still looks like one.
        assert!(looks_like_portrait_image(&[0xFF, 0xD8, 0xFF, 0xE0, 9]));
        assert!(!portrait_bytes_ok(&[0xFF, 0xD8, 0xFF, 0xE0, 9]));
    }

    #[test]
    fn portrait_messages_roundtrip_and_reject_oversize() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        assert!(looks_like_portrait_image(&jpeg));
        assert!(!looks_like_portrait_image(b"<svg>"));
        let set = ClientMsg::SetPortrait { bytes: jpeg.to_vec() };
        assert_eq!(ClientMsg::decode(&set.encode()).unwrap(), set);
        assert_eq!(decode_client_display(&set.encode()).unwrap().0, set);
        let empty = ClientMsg::SetPortrait { bytes: vec![] };
        assert_eq!(ClientMsg::decode(&empty.encode()).unwrap(), empty);
        let msg = ServerMsg::Portrait { slot: 7, bytes: jpeg.to_vec() };
        assert_eq!(ServerMsg::decode(&msg.encode()).unwrap(), msg);
        assert_eq!(decode_server_display(&msg.encode()).unwrap().0, msg);
        // A hand-built frame that claims more than the cap is refused before reading it.
        let mut big = ServerMsg::Portrait { slot: 0, bytes: vec![] }.encode();
        let n = big.len();
        big[n - 4..].copy_from_slice(&((MAX_PORTRAIT_BYTES + 1) as u32).to_le_bytes());
        big.extend(std::iter::repeat_n(0u8, MAX_PORTRAIT_BYTES + 1));
        assert!(ServerMsg::decode(&big).is_err());
        let bad_slot = ServerMsg::Portrait { slot: MAX_TANKS as u8, bytes: vec![] }.encode();
        assert!(ServerMsg::decode(&bad_slot).is_err());
        let seat = ClientMsg::SetSeatPortrait { slot: 5, bytes: jpeg.to_vec() };
        assert_eq!(ClientMsg::decode(&seat.encode()).unwrap(), seat);
        let bad_seat = ClientMsg::SetSeatPortrait { slot: MAX_TANKS as u8, bytes: vec![] }.encode();
        assert!(ClientMsg::decode(&bad_seat).is_err());
    }

}
