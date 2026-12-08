//! 纯净 4399 v4.0 跨平台二进制联机协议（零外部依赖，完整兼容 Native 与 wasm32）。

#![forbid(unsafe_code)]

use std::fmt;

use tank_core::{
    BattleOptions, BattleSettings, CrateSettings, MazeOptions, MAX_TANKS,
};

pub const PROTOCOL_MAGIC: [u8; 2] = *b"TT";
pub const NET_PROTOCOL_VERSION: u8 = 1;
pub const DEFAULT_SERVER_PORT: u16 = 18080;
/// Client -> Server 二进制帧标记：房主设置/清除当前房间的自定义地图 JSON（`CustomMapWire`）。
pub const CLIENT_TAG_SET_CUSTOM_MAP: u8 = 7;
/// Server -> Client 二进制帧标记：服务端向房间内客户端广播当前自定义地图 JSON（`CustomMapWire`）。
pub const SERVER_TAG_CUSTOM_MAP: u8 = 8;
/// 联机传输的单个自定义地图 JSON 最大字节数（256 KiB）。
pub const MAX_CUSTOM_MAP_JSON_BYTES: usize = 256 * 1024;
/// `ServerMsg::MatchStart` 标志字节中用于标识末尾附带可选 `custom_map_json` 的位掩码。
const MATCH_START_FLAG_CUSTOM_MAP: u8 = 1 << 3;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SeatRole {
    Human = 0,
    BotBridge = 1,
    ServerLaika = 2,
    Spectator = 3,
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
    pub brawl_mode: bool,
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
            brawl_mode: false,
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchStartInfo {
    pub seed: u64,
    pub tank_count: u8,
    pub fixed_maze: Option<MazeOptions>,
    pub options: BattleOptions,
    pub seat_names: Vec<String>,
    pub your_slot: Option<u8>,
    pub brawl_mode: bool,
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
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClientMsg {
    JoinRoom {
        room_id: String,
        player_name: String,
        role: SeatRole,
        reconnect_token: Option<u64>,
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
    RequestSnapshot {
        from_tick: u64,
    },
    Ping {
        client_time_ms: u64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerMsg {
    Welcome {
        client_id: u32,
        reconnect_token: u64,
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
            | (u8::from(cfg.team_2v2) << 2);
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
        if bytes[2] != NET_PROTOCOL_VERSION {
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

    fn f32(&mut self) -> Result<f32, NetError> {
        let mut a = [0u8; 4];
        a.copy_from_slice(self.slice(4)?);
        Ok(f32::from_le_bytes(a))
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
            brawl_mode: (flags & 1) != 0,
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
            });
        }
        Ok(out)
    }
}

impl ClientMsg {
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
                    w.u64(tok);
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
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, NetError> {
        let (tag, mut r) = Reader::open(bytes)?;
        match tag {
            1 => Ok(Self::JoinRoom {
                room_id: r.str(64)?,
                player_name: r.str(64)?,
                role: SeatRole::from_u8(r.u8()?)?,
                reconnect_token: if r.bool()? { Some(r.u64()?) } else { None },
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
                    v => return Err(NetError::InvalidTag(v)),
                };
                Ok(Self::HostCommand(act))
            }
            4 => Ok(Self::InputTick {
                tick: r.u64()?,
                input_byte: r.u8()? & 0x1F,
                client_checksum: if r.bool()? { Some(r.u64()?) } else { None },
            }),
            5 => Ok(Self::RequestSnapshot { from_tick: r.u64()? }),
            6 => Ok(Self::Ping {
                client_time_ms: r.u64()?,
            }),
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
                w.u64(*reconnect_token);
                w.opt_slot(*your_slot);
                w.bool(*is_host);
                w.str(room_id);
                w.room_config(*config);
                w.seats(seats);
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
                    | (u8::from(info.team_2v2) << 2);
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
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, NetError> {
        let (tag, mut r) = Reader::open(bytes)?;
        match tag {
            1 => Ok(Self::Welcome {
                client_id: r.u32()?,
                reconnect_token: r.u64()?,
                your_slot: r.opt_slot()?,
                is_host: r.bool()?,
                room_id: r.str(64)?,
                config: r.room_config()?,
                seats: r.seats()?,
            }),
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
            v => Err(NetError::InvalidTag(v)),
        }
    }
}

/// 线缆兼容的自定义地图载荷（`TT` v1，客户端设置 tag=7 / 服务端广播 tag=8），
/// 用于房主指定自定义地图并由 `tank_server` 在 Welcome / LobbyUpdate / 回合开始时向全员下发地图 JSON，
/// 使未在本地安装该地图的客户端也能无障碍联机游玩，同时完全兼容既有 v1 二进制帧。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomMapWire {
    pub custom_map_json: Option<String>,
}

impl CustomMapWire {
    pub const fn new(custom_map_json: Option<String>) -> Self {
        Self { custom_map_json }
    }

    #[inline]
    pub fn is_client_frame(bytes: &[u8]) -> bool {
        bytes.len() >= 4
            && bytes[0..2] == PROTOCOL_MAGIC
            && bytes[2] == NET_PROTOCOL_VERSION
            && bytes[3] == CLIENT_TAG_SET_CUSTOM_MAP
    }

    #[inline]
    pub fn is_server_frame(bytes: &[u8]) -> bool {
        bytes.len() >= 4
            && bytes[0..2] == PROTOCOL_MAGIC
            && bytes[2] == NET_PROTOCOL_VERSION
            && bytes[3] == SERVER_TAG_CUSTOM_MAP
    }

    /// 编码 Client -> Server 的设置/清除自定义地图帧（tag 7）。
    pub fn encode_client_set(&self) -> Result<Vec<u8>, NetError> {
        self.encode_with_tag(CLIENT_TAG_SET_CUSTOM_MAP)
    }

    /// 解码 Client -> Server 的设置/清除自定义地图帧（tag 7）。
    pub fn decode_client_set(bytes: &[u8]) -> Result<Self, NetError> {
        Self::decode_with_tag(bytes, CLIENT_TAG_SET_CUSTOM_MAP)
    }

    /// 编码 Server -> Client 的广播自定义地图帧（tag 8）。
    pub fn encode_server_sync(&self) -> Result<Vec<u8>, NetError> {
        self.encode_with_tag(SERVER_TAG_CUSTOM_MAP)
    }

    /// 解码 Server -> Client 的广播自定义地图帧（tag 8）。
    pub fn decode_server_sync(bytes: &[u8]) -> Result<Self, NetError> {
        Self::decode_with_tag(bytes, SERVER_TAG_CUSTOM_MAP)
    }

    fn encode_with_tag(&self, tag: u8) -> Result<Vec<u8>, NetError> {
        let extra = self.custom_map_json.as_deref().map_or(0, str::len);
        if extra > MAX_CUSTOM_MAP_JSON_BYTES {
            return Err(NetError::LimitExceeded("custom_map_json"));
        }
        let mut w = Writer::new(8 + extra, tag);
        match &self.custom_map_json {
            Some(json) => {
                w.bool(true);
                w.u32(json.len() as u32);
                w.buf.extend_from_slice(json.as_bytes());
            }
            None => w.bool(false),
        }
        Ok(w.finish())
    }

    fn decode_with_tag(bytes: &[u8], expected_tag: u8) -> Result<Self, NetError> {
        let (tag, mut r) = Reader::open(bytes)?;
        if tag != expected_tag {
            return Err(NetError::InvalidTag(tag));
        }
        let custom_map_json = if r.bool()? {
            let len = r.u32()? as usize;
            if len > MAX_CUSTOM_MAP_JSON_BYTES {
                return Err(NetError::LimitExceeded("custom_map_json"));
            }
            let raw = r.slice(len)?;
            let text = std::str::from_utf8(raw)
                .map(str::to_string)
                .map_err(|_| NetError::InvalidUtf8)?;
            Some(text)
        } else {
            None
        };
        Ok(Self { custom_map_json })
    }
}

/// 线缆兼容地编码 `ServerMsg::MatchStart`，并在提供 `custom_map_json` 时于帧尾附带地图 JSON
/// （置位 `flags` 第 3 位；未支持自定义地图的旧版客户端仍可无损解码基础 `MatchStartInfo`）。
pub fn encode_match_start_with_custom_map(
    info: &MatchStartInfo,
    custom_map_json: Option<&str>,
) -> Result<Vec<u8>, NetError> {
    if let Some(json) = custom_map_json {
        if json.len() > MAX_CUSTOM_MAP_JSON_BYTES {
            return Err(NetError::LimitExceeded("custom_map_json"));
        }
    }
    let mut bytes = ServerMsg::MatchStart(info.clone()).encode();
    if let Some(json) = custom_map_json {
        if let Some(flags) = bytes.last_mut() {
            *flags |= MATCH_START_FLAG_CUSTOM_MAP;
        }
        bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
        bytes.extend_from_slice(json.as_bytes());
    }
    Ok(bytes)
}

/// 解码 `ServerMsg`，并自动提取 `MatchStart` 帧尾附带的可选 `custom_map_json`。
pub fn decode_server_msg_with_custom_map(
    bytes: &[u8],
) -> Result<(ServerMsg, Option<String>), NetError> {
    let (tag, mut r) = Reader::open(bytes)?;
    if tag != 3 {
        return Ok((ServerMsg::decode(bytes)?, None));
    }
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
    let custom_map_json = if (flags & MATCH_START_FLAG_CUSTOM_MAP) != 0 {
        let len = r.u32()? as usize;
        if len > MAX_CUSTOM_MAP_JSON_BYTES {
            return Err(NetError::LimitExceeded("custom_map_json"));
        }
        let raw = r.slice(len)?;
        Some(
            std::str::from_utf8(raw)
                .map(str::to_string)
                .map_err(|_| NetError::InvalidUtf8)?,
        )
    } else {
        None
    };
    Ok((
        ServerMsg::MatchStart(MatchStartInfo {
            seed,
            tank_count,
            fixed_maze,
            options: battle.with_crates(crates),
            seat_names,
            your_slot,
            brawl_mode: (flags & 1) != 0,
            spread_spawns: (flags & 2) != 0,
            team_2v2: (flags & 4) != 0,
        }),
        custom_map_json,
    ))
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
    let input_byte = r.u8()? & 0x1F;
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
    Ok((
        ClientMsg::InputTick {
            tick,
            input_byte,
            client_checksum,
        },
        mouse,
    ))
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

/// 解码 `ServerMsg`，并同时提取 `MatchStart` 的自定义地图 JSON 与 `TickBroadcast` 的鼠标瞄准载荷。
pub fn decode_server_msg_with_extras(
    bytes: &[u8],
) -> Result<(ServerMsg, Option<String>, Vec<Option<MouseAimInput>>), NetError> {
    let (tag, mut r) = Reader::open(bytes)?;
    if tag != 4 {
        let (msg, map) = decode_server_msg_with_custom_map(bytes)?;
        return Ok((msg, map, Vec::new()));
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
        None,
        mouse_aims,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::TankInput;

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
                brawl_mode: true,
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
    fn custom_map_wire_and_match_start_extension_round_trip_wire_compatibly() {
        let sample_json =
            r#"{"width":4,"height":3,"passages":[[0,0,1,0]],"spawns":[[0,0],[3,2]]}"#.to_string();

        // Client tag 7 & Server tag 8 round-trip (Some & None)
        for payload in [Some(sample_json.clone()), None] {
            let wire = CustomMapWire::new(payload.clone());
            let c_bytes = wire.encode_client_set().unwrap();
            assert!(CustomMapWire::is_client_frame(&c_bytes));
            assert!(!CustomMapWire::is_server_frame(&c_bytes));
            assert_eq!(CustomMapWire::decode_client_set(&c_bytes).unwrap(), wire);

            let s_bytes = wire.encode_server_sync().unwrap();
            assert!(CustomMapWire::is_server_frame(&s_bytes));
            assert!(!CustomMapWire::is_client_frame(&s_bytes));
            assert_eq!(CustomMapWire::decode_server_sync(&s_bytes).unwrap(), wire);
        }

        // Oversized payload rejected cleanly
        let huge = CustomMapWire::new(Some("x".repeat(MAX_CUSTOM_MAP_JSON_BYTES + 1)));
        assert_eq!(
            huge.encode_server_sync(),
            Err(NetError::LimitExceeded("custom_map_json"))
        );

        // MatchStart with inline custom_map_json stays readable by both legacy ServerMsg::decode
        // and decode_server_msg_with_custom_map!
        let info = MatchStartInfo {
            seed: 4399,
            tank_count: 2,
            fixed_maze: None,
            options: RoomConfig::default().to_battle_options(),
            seat_names: vec!["P1".into(), "P2".into()],
            your_slot: Some(0),
            brawl_mode: false,
            spread_spawns: false,
            team_2v2: false,
        };
        let ext_bytes =
            encode_match_start_with_custom_map(&info, Some(&sample_json)).unwrap();
        assert_eq!(
            ServerMsg::decode(&ext_bytes).unwrap(),
            ServerMsg::MatchStart(info.clone())
        );
        let (decoded_msg, decoded_map) = decode_server_msg_with_custom_map(&ext_bytes).unwrap();
        assert_eq!(decoded_msg, ServerMsg::MatchStart(info.clone()));
        assert_eq!(decoded_map, Some(sample_json));

        let plain_bytes = encode_match_start_with_custom_map(&info, None).unwrap();
        assert_eq!(plain_bytes, ServerMsg::MatchStart(info.clone()).encode());
        let (decoded_plain, decoded_none) =
            decode_server_msg_with_custom_map(&plain_bytes).unwrap();
        assert_eq!(decoded_plain, ServerMsg::MatchStart(info));
        assert_eq!(decoded_none, None);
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
        let (s_msg, s_map, s_aims) = decode_server_msg_with_extras(&ext_tb).unwrap();
        assert_eq!(s_msg, ServerMsg::TickBroadcast(frame));
        assert_eq!(s_map, None);
        assert_eq!(s_aims, aims);
    }
}
