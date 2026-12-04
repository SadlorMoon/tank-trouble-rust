//! 跨平台极简二进制网络协议层（纯 Rust，零第三方运行时依赖，原生支持 Windows/Linux/macOS/WASM）：
//! - 面向低配小带宽服务器（16 车同局仅约 16 字节/帧输入流，`~0.44 Mbps` 总出带宽，服务端 0 外部 AI 算力）；
//! - 统一服务于桌面客户端、本机 SDK Bot 远程桥接（模式 A）、WASM 网页客户端及未来模式 B1 战争迷雾扩展。

#![forbid(unsafe_code)]

use std::fmt;

use tank_core::{
    BattleOptions, BattleSettings, CrateSettings, FriendlyFirePolicy, MazeOptions, Point,
    RuleProfile, TankId, TankInput, TeamPing, TeamPingKind, MAX_TANKS,
};

pub const PROTOCOL_MAGIC: [u8; 2] = *b"TT";
pub const NET_PROTOCOL_VERSION: u8 = 1;
pub const DEFAULT_SERVER_PORT: u16 = 18080;

#[inline]
pub fn encode_input_byte(input: TankInput) -> u8 {
    u8::from(input.forward)
        | (u8::from(input.backward) << 1)
        | (u8::from(input.left) << 2)
        | (u8::from(input.right) << 3)
        | (u8::from(input.fire) << 4)
}

#[inline]
pub fn decode_input_byte(byte: u8) -> TankInput {
    TankInput {
        forward: (byte & 1) != 0,
        backward: (byte & 2) != 0,
        left: (byte & 4) != 0,
        right: (byte & 8) != 0,
        fire: (byte & 16) != 0,
    }
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomConfig {
    pub max_tanks: u8,
    pub arena_balanced: bool,
    pub friendly_fire: FriendlyFirePolicy,
    pub delay_ticks: u8,
    /// 预留模式 B1（强防作弊排位雾裁剪快照），MVP 模式 A 默认 false。
    pub fog_of_war_mode: bool,
}

impl Default for RoomConfig {
    fn default() -> Self {
        Self {
            max_tanks: 8,
            arena_balanced: true,
            friendly_fire: FriendlyFirePolicy::Full,
            delay_ticks: 0,
            fog_of_war_mode: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbySeat {
    pub slot: u8,
    pub occupied: bool,
    pub role: SeatRole,
    pub team: Option<u8>,
    pub ready: bool,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchStartInfo {
    pub seed: u64,
    pub tank_count: u8,
    pub maze: MazeOptions,
    pub options: BattleOptions,
    pub bot_names: Vec<String>,
    pub your_slot: Option<u8>,
}

/// 网络线缆上的标准队内战术信号（仅 5 种公开语义，无任意私有字节）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetPing {
    pub sender: u8,
    pub team: u8,
    pub tick: u64,
    pub kind: TeamPingKind,
    pub position: Point,
}

impl From<TeamPing> for NetPing {
    fn from(p: TeamPing) -> Self {
        Self {
            sender: p.sender as u8,
            team: p.team,
            tick: p.tick,
            kind: p.kind,
            position: p.position,
        }
    }
}

impl From<NetPing> for TeamPing {
    fn from(p: NetPing) -> Self {
        Self {
            sender: usize::from(p.sender),
            team: p.team,
            tick: p.tick,
            kind: p.kind,
            position: p.position,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TickFrame {
    pub tick: u64,
    /// 每辆坦克仅 1 字节位掩码（`encode_input_byte`）。
    pub inputs: Vec<u8>,
    /// 经服务端按接收者队伍严格隔离过滤后的战术信号。
    pub pings: Vec<NetPing>,
    /// 周期下发（如每 25 tick）的服务端权威 `Battle::state_checksum()`，用于 0 开销失步检测。
    pub server_checksum: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostAction {
    StartMatch { seed: Option<u64> },
    AddLaika { team: Option<u8> },
    RemoveLaika,
    RestartRound,
    SetConfig(RoomConfig),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClientMsg {
    JoinRoom {
        room_id: String,
        player_name: String,
        role: SeatRole,
        preferred_team: Option<u8>,
    },
    ConfigureSeat {
        team: Option<u8>,
        ready: bool,
    },
    HostCommand(HostAction),
    InputTick {
        tick: u64,
        input_byte: u8,
        ping: Option<NetPing>,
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
        room_id: String,
        client_id: u32,
        your_slot: Option<u8>,
        is_host: bool,
        config: RoomConfig,
    },
    LobbyUpdate {
        room_id: String,
        seats: Vec<LobbySeat>,
        in_match: bool,
        config: RoomConfig,
    },
    MatchStart(MatchStartInfo),
    TickBroadcast(TickFrame),
    /// 完整确定性 `Battle::to_state_bytes()` 状态快照，用于断线重连、观战中途加入与失步自愈。
    StateSnapshot {
        tick: u64,
        round: u64,
        state_bytes: Vec<u8>,
        active_pings: Vec<NetPing>,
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

// ============================================================================
// 紧凑二进制编解码器
// ============================================================================

struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn new(cap: usize, tag: u8) -> Self {
        let mut buf = Vec::with_capacity(cap);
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

    fn opt_team(&mut self, team: Option<u8>) {
        self.u8(team.filter(|t| (1..=4).contains(t)).unwrap_or(0));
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
        self.bool(cfg.arena_balanced);
        self.u8(match cfg.friendly_fire {
            FriendlyFirePolicy::Full => 0,
            FriendlyFirePolicy::SelfOnly => 1,
            FriendlyFirePolicy::Off => 2,
        });
        self.u8(cfg.delay_ticks);
        self.bool(cfg.fog_of_war_mode);
    }

    fn net_ping(&mut self, p: NetPing) {
        self.u8(p.sender);
        self.u8(p.team);
        self.u64(p.tick);
        match p.kind {
            TeamPingKind::Focus { target } => {
                self.u8(0);
                self.u8(target as u8);
            }
            TeamPingKind::HoldLine => {
                self.u8(1);
                self.u8(255);
            }
            TeamPingKind::TakeCrate => {
                self.u8(2);
                self.u8(255);
            }
            TeamPingKind::MineWarning => {
                self.u8(3);
                self.u8(255);
            }
            TeamPingKind::Retreat => {
                self.u8(4);
                self.u8(255);
            }
        }
        self.f64(p.position.x);
        self.f64(p.position.y);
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

    fn exact<const N: usize>(&mut self) -> Result<[u8; N], NetError> {
        if self.bytes.len().saturating_sub(self.pos) < N {
            return Err(NetError::Truncated);
        }
        let mut out = [0u8; N];
        out.copy_from_slice(&self.bytes[self.pos..self.pos + N]);
        self.pos += N;
        Ok(out)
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
        Ok(self.exact::<1>()?[0])
    }

    fn bool(&mut self) -> Result<bool, NetError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            v => Err(NetError::InvalidTag(v)),
        }
    }

    fn u16(&mut self) -> Result<u16, NetError> {
        Ok(u16::from_le_bytes(self.exact::<2>()?))
    }

    fn u32(&mut self) -> Result<u32, NetError> {
        Ok(u32::from_le_bytes(self.exact::<4>()?))
    }

    fn u64(&mut self) -> Result<u64, NetError> {
        Ok(u64::from_le_bytes(self.exact::<8>()?))
    }

    fn f64(&mut self) -> Result<f64, NetError> {
        Ok(f64::from_le_bytes(self.exact::<8>()?))
    }

    fn opt_team(&mut self) -> Result<Option<u8>, NetError> {
        let v = self.u8()?;
        Ok((1..=4).contains(&v).then_some(v))
    }

    fn opt_slot(&mut self) -> Result<Option<u8>, NetError> {
        let v = self.u8()?;
        Ok((v != 255).then_some(v))
    }

    fn str(&mut self, max: usize) -> Result<String, NetError> {
        let len = usize::from(self.u16()?);
        if len > max {
            return Err(NetError::LimitExceeded("string"));
        }
        let raw = self.slice(len)?;
        std::str::from_utf8(raw)
            .map(str::to_string)
            .map_err(|_| NetError::InvalidUtf8)
    }

    fn room_config(&mut self) -> Result<RoomConfig, NetError> {
        let max_tanks = self.u8()?.clamp(2, MAX_TANKS as u8);
        let arena_balanced = self.bool()?;
        let friendly_fire = match self.u8()? {
            0 => FriendlyFirePolicy::Full,
            1 => FriendlyFirePolicy::SelfOnly,
            2 => FriendlyFirePolicy::Off,
            v => return Err(NetError::InvalidTag(v)),
        };
        let delay_ticks = self.u8()?;
        let fog_of_war_mode = self.bool()?;
        Ok(RoomConfig {
            max_tanks,
            arena_balanced,
            friendly_fire,
            delay_ticks,
            fog_of_war_mode,
        })
    }

    fn net_ping(&mut self) -> Result<NetPing, NetError> {
        let sender = self.u8()?;
        let team = self.u8()?;
        let tick = self.u64()?;
        let kind_tag = self.u8()?;
        let target = self.u8()?;
        let kind = match kind_tag {
            0 => TeamPingKind::Focus {
                target: usize::from(target) as TankId,
            },
            1 => TeamPingKind::HoldLine,
            2 => TeamPingKind::TakeCrate,
            3 => TeamPingKind::MineWarning,
            4 => TeamPingKind::Retreat,
            v => return Err(NetError::InvalidTag(v)),
        };
        let position = Point::new(self.f64()?, self.f64()?);
        Ok(NetPing {
            sender,
            team,
            tick,
            kind,
            position,
        })
    }
}

impl ClientMsg {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::JoinRoom {
                room_id,
                player_name,
                role,
                preferred_team,
            } => {
                let mut w = Writer::new(48, 1);
                w.str(room_id);
                w.str(player_name);
                w.u8(*role as u8);
                w.opt_team(*preferred_team);
                w.finish()
            }
            Self::ConfigureSeat { team, ready } => {
                let mut w = Writer::new(8, 2);
                w.opt_team(*team);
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
                    HostAction::AddLaika { team } => {
                        w.u8(1);
                        w.opt_team(team);
                    }
                    HostAction::RemoveLaika => w.u8(2),
                    HostAction::RestartRound => w.u8(3),
                    HostAction::SetConfig(cfg) => {
                        w.u8(4);
                        w.room_config(cfg);
                    }
                }
                w.finish()
            }
            Self::InputTick {
                tick,
                input_byte,
                ping,
                client_checksum,
            } => {
                let mut w = Writer::new(32, 4);
                w.u64(*tick);
                w.u8(*input_byte);
                w.bool(ping.is_some());
                if let Some(p) = *ping {
                    w.net_ping(p);
                }
                w.bool(client_checksum.is_some());
                if let Some(c) = *client_checksum {
                    w.u64(c);
                }
                w.finish()
            }
            Self::RequestSnapshot { from_tick } => {
                let mut w = Writer::new(16, 5);
                w.u64(*from_tick);
                w.finish()
            }
            Self::Ping { client_time_ms } => {
                let mut w = Writer::new(16, 6);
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
                preferred_team: r.opt_team()?,
            }),
            2 => Ok(Self::ConfigureSeat {
                team: r.opt_team()?,
                ready: r.bool()?,
            }),
            3 => {
                let act = match r.u8()? {
                    0 => HostAction::StartMatch {
                        seed: if r.bool()? { Some(r.u64()?) } else { None },
                    },
                    1 => HostAction::AddLaika {
                        team: r.opt_team()?,
                    },
                    2 => HostAction::RemoveLaika,
                    3 => HostAction::RestartRound,
                    4 => HostAction::SetConfig(r.room_config()?),
                    v => return Err(NetError::InvalidTag(v)),
                };
                Ok(Self::HostCommand(act))
            }
            4 => {
                let tick = r.u64()?;
                let input_byte = r.u8()?;
                let ping = if r.bool()? {
                    Some(r.net_ping()?)
                } else {
                    None
                };
                let client_checksum = if r.bool()? { Some(r.u64()?) } else { None };
                Ok(Self::InputTick {
                    tick,
                    input_byte,
                    ping,
                    client_checksum,
                })
            }
            5 => Ok(Self::RequestSnapshot {
                from_tick: r.u64()?,
            }),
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
                room_id,
                client_id,
                your_slot,
                is_host,
                config,
            } => {
                let mut w = Writer::new(48, 1);
                w.str(room_id);
                w.u32(*client_id);
                w.opt_slot(*your_slot);
                w.bool(*is_host);
                w.room_config(*config);
                w.finish()
            }
            Self::LobbyUpdate {
                room_id,
                seats,
                in_match,
                config,
            } => {
                let mut w = Writer::new(128, 2);
                w.str(room_id);
                w.bool(*in_match);
                w.room_config(*config);
                w.u8(seats.len().min(MAX_TANKS) as u8);
                for s in seats.iter().take(MAX_TANKS) {
                    w.u8(s.slot);
                    w.bool(s.occupied);
                    w.u8(s.role as u8);
                    w.opt_team(s.team);
                    w.bool(s.ready);
                    w.str(&s.name);
                }
                w.finish()
            }
            Self::MatchStart(info) => {
                let mut w = Writer::new(160, 3);
                w.u64(info.seed);
                w.u8(info.tank_count);
                w.u32(info.maze.width);
                w.u32(info.maze.height);
                w.bool(info.maze.open_dead_ends);
                w.u32(info.options.battle.max_bullets as u32);
                w.bool(info.options.battle.use_smooth_collision);
                w.u32(info.options.crates.max_crates() as u32);
                w.f64(info.options.crates.spawn_interval_multiplier());
                w.u8(match info.options.rule_profile {
                    RuleProfile::Classic4399 => 0,
                    RuleProfile::ArenaBalanced => 1,
                });
                w.u8(match info.options.friendly_fire {
                    FriendlyFirePolicy::Full => 0,
                    FriendlyFirePolicy::SelfOnly => 1,
                    FriendlyFirePolicy::Off => 2,
                });
                w.bool(info.options.round_timeout_ticks.is_some());
                if let Some(t) = info.options.round_timeout_ticks {
                    w.u32(t);
                }
                for &team in info.options.teams.iter().take(usize::from(info.tank_count)) {
                    w.opt_team(team);
                }
                w.u8(info.options.lives_per_tank.clamp(1, 5));
                w.u8(match info.options.symmetry {
                    tank_core::MazeSymmetry::None => 0,
                    tank_core::MazeSymmetry::MirrorX => 1,
                    tank_core::MazeSymmetry::Point180 => 2,
                });
                w.bool(info.options.airdrop_enabled);
                w.bool(info.options.storm_start_tick.is_some());
                if let Some(t) = info.options.storm_start_tick {
                    w.u32(t);
                }
                w.bool(info.options.mine_limit_per_tank.is_some());
                if let Some(m) = info.options.mine_limit_per_tank {
                    w.u8(m);
                }
                w.bool(info.options.mine_ttl_ticks.is_some());
                if let Some(t) = info.options.mine_ttl_ticks {
                    w.u32(t);
                }
                w.u8(info.bot_names.len().min(MAX_TANKS) as u8);
                for name in info.bot_names.iter().take(MAX_TANKS) {
                    w.str(name);
                }
                w.opt_slot(info.your_slot);
                w.finish()
            }
            Self::TickBroadcast(frame) => {
                let mut w = Writer::new(24 + frame.inputs.len() + frame.pings.len() * 28, 4);
                w.u64(frame.tick);
                w.u8(frame.inputs.len().min(MAX_TANKS) as u8);
                for &b in frame.inputs.iter().take(MAX_TANKS) {
                    w.u8(b);
                }
                w.u8(frame.pings.len().min(32) as u8);
                for &p in frame.pings.iter().take(32) {
                    w.net_ping(p);
                }
                w.bool(frame.server_checksum.is_some());
                if let Some(c) = frame.server_checksum {
                    w.u64(c);
                }
                w.finish()
            }
            Self::StateSnapshot {
                tick,
                round,
                state_bytes,
                active_pings,
            } => {
                let mut w = Writer::new(32 + state_bytes.len() + active_pings.len() * 28, 5);
                w.u64(*tick);
                w.u64(*round);
                w.u32(state_bytes.len() as u32);
                w.buf.extend_from_slice(state_bytes);
                w.u8(active_pings.len().min(32) as u8);
                for &p in active_pings.iter().take(32) {
                    w.net_ping(p);
                }
                w.finish()
            }
            Self::Pong {
                client_time_ms,
                server_tick,
            } => {
                let mut w = Writer::new(24, 6);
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
                room_id: r.str(64)?,
                client_id: r.u32()?,
                your_slot: r.opt_slot()?,
                is_host: r.bool()?,
                config: r.room_config()?,
            }),
            2 => {
                let room_id = r.str(64)?;
                let in_match = r.bool()?;
                let config = r.room_config()?;
                let count = usize::from(r.u8()?);
                if count > MAX_TANKS {
                    return Err(NetError::LimitExceeded("seats"));
                }
                let mut seats = Vec::with_capacity(count);
                for _ in 0..count {
                    seats.push(LobbySeat {
                        slot: r.u8()?,
                        occupied: r.bool()?,
                        role: SeatRole::from_u8(r.u8()?)?,
                        team: r.opt_team()?,
                        ready: r.bool()?,
                        name: r.str(64)?,
                    });
                }
                Ok(Self::LobbyUpdate {
                    room_id,
                    seats,
                    in_match,
                    config,
                })
            }
            3 => {
                let seed = r.u64()?;
                let tank_count = r.u8()?;
                if tank_count == 0 || usize::from(tank_count) > MAX_TANKS {
                    return Err(NetError::LimitExceeded("tank_count"));
                }
                let maze = MazeOptions {
                    width: r.u32()?,
                    height: r.u32()?,
                    open_dead_ends: r.bool()?,
                };
                let battle = BattleSettings {
                    max_bullets: r.u32()? as usize,
                    use_smooth_collision: r.bool()?,
                };
                let crates = CrateSettings::new(r.u32()? as usize, r.f64()?);
                let rule_profile = match r.u8()? {
                    0 => RuleProfile::Classic4399,
                    1 => RuleProfile::ArenaBalanced,
                    v => return Err(NetError::InvalidTag(v)),
                };
                let friendly_fire = match r.u8()? {
                    0 => FriendlyFirePolicy::Full,
                    1 => FriendlyFirePolicy::SelfOnly,
                    2 => FriendlyFirePolicy::Off,
                    v => return Err(NetError::InvalidTag(v)),
                };
                let round_timeout_ticks = if r.bool()? { Some(r.u32()?) } else { None };
                let mut teams = [None; MAX_TANKS];
                for slot in teams.iter_mut().take(usize::from(tank_count)) {
                    *slot = r.opt_team()?;
                }
                let lives_per_tank = r.u8()?.clamp(1, 5);
                let symmetry = match r.u8()? {
                    0 => tank_core::MazeSymmetry::None,
                    1 => tank_core::MazeSymmetry::MirrorX,
                    2 => tank_core::MazeSymmetry::Point180,
                    v => return Err(NetError::InvalidTag(v)),
                };
                let airdrop_enabled = r.bool()?;
                let storm_start_tick = if r.bool()? { Some(r.u32()?) } else { None };
                let mine_limit_per_tank = if r.bool()? { Some(r.u8()?) } else { None };
                let mine_ttl_ticks = if r.bool()? { Some(r.u32()?) } else { None };
                let name_cnt = usize::from(r.u8()?);
                if name_cnt > MAX_TANKS {
                    return Err(NetError::LimitExceeded("bot_names"));
                }
                let mut bot_names = Vec::with_capacity(name_cnt);
                for _ in 0..name_cnt {
                    bot_names.push(r.str(64)?);
                }
                let your_slot = r.opt_slot()?;
                Ok(Self::MatchStart(MatchStartInfo {
                    seed,
                    tank_count,
                    maze,
                    options: BattleOptions {
                        battle,
                        crates,
                        rule_profile,
                        friendly_fire,
                        round_timeout_ticks,
                        teams,
                        lives_per_tank,
                        symmetry,
                        airdrop_enabled,
                        storm_start_tick,
                        mine_limit_per_tank,
                        mine_ttl_ticks,
                    },
                    bot_names,
                    your_slot,
                }))
            }
            4 => {
                let tick = r.u64()?;
                let in_len = usize::from(r.u8()?);
                if in_len > MAX_TANKS {
                    return Err(NetError::LimitExceeded("inputs"));
                }
                let inputs = r.slice(in_len)?.to_vec();
                let p_len = usize::from(r.u8()?);
                if p_len > 32 {
                    return Err(NetError::LimitExceeded("pings"));
                }
                let mut pings = Vec::with_capacity(p_len);
                for _ in 0..p_len {
                    pings.push(r.net_ping()?);
                }
                let server_checksum = if r.bool()? { Some(r.u64()?) } else { None };
                Ok(Self::TickBroadcast(TickFrame {
                    tick,
                    inputs,
                    pings,
                    server_checksum,
                }))
            }
            5 => {
                let tick = r.u64()?;
                let round = r.u64()?;
                let s_len = r.u32()? as usize;
                if s_len > 2 * 1024 * 1024 {
                    return Err(NetError::LimitExceeded("state_bytes"));
                }
                let state_bytes = r.slice(s_len)?.to_vec();
                let p_len = usize::from(r.u8()?);
                if p_len > 32 {
                    return Err(NetError::LimitExceeded("active_pings"));
                }
                let mut active_pings = Vec::with_capacity(p_len);
                for _ in 0..p_len {
                    active_pings.push(r.net_ping()?);
                }
                Ok(Self::StateSnapshot {
                    tick,
                    round,
                    state_bytes,
                    active_pings,
                })
            }
            6 => Ok(Self::Pong {
                client_time_ms: r.u64()?,
                server_tick: r.u64()?,
            }),
            7 => Ok(Self::Error {
                code: r.u16()?,
                message: r.str(512)?,
            }),
            v => Err(NetError::InvalidTag(v)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::Battle;

    #[test]
    fn client_and_server_messages_round_trip_and_stay_compact() {
        let ping = NetPing {
            sender: 2,
            team: 1,
            tick: 42,
            kind: TeamPingKind::Focus { target: 7 },
            position: Point::new(128.5, 240.25),
        };
        let c_msgs = [
            ClientMsg::JoinRoom {
                room_id: "room-6v2".into(),
                player_name: "striker-1".into(),
                role: SeatRole::BotBridge,
                preferred_team: Some(1),
            },
            ClientMsg::ConfigureSeat {
                team: Some(2),
                ready: true,
            },
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(2026) }),
            ClientMsg::HostCommand(HostAction::AddLaika { team: Some(2) }),
            ClientMsg::HostCommand(HostAction::SetConfig(RoomConfig::default())),
            ClientMsg::InputTick {
                tick: 99,
                input_byte: encode_input_byte(TankInput {
                    forward: true,
                    right: true,
                    fire: true,
                    ..TankInput::default()
                }),
                ping: Some(ping),
                client_checksum: Some(0xDEAD_BEEF_1234_5678),
            },
            ClientMsg::RequestSnapshot { from_tick: 99 },
            ClientMsg::Ping {
                client_time_ms: 123456,
            },
        ];
        for m in &c_msgs {
            let enc = m.encode();
            let dec = ClientMsg::decode(&enc).unwrap();
            assert_eq!(&dec, m);
        }

        // 16P tick broadcast without pings should be tiny (~31 bytes!)
        let tick16 = ServerMsg::TickBroadcast(TickFrame {
            tick: 1200,
            inputs: vec![0x15; 16],
            pings: Vec::new(),
            server_checksum: None,
        });
        let raw_tick16 = tick16.encode();
        assert!(
            raw_tick16.len() <= 35,
            "16P tick frame should stay tiny, got {} bytes",
            raw_tick16.len()
        );
        assert_eq!(ServerMsg::decode(&raw_tick16).unwrap(), tick16);

        // Full Battle state snapshot round-trip inside ServerMsg::StateSnapshot
        let battle = Battle::new_random_round_with_options(
            8,
            BattleOptions::arena(8),
            Some(MazeOptions::for_arena(8)),
            2026,
        )
        .unwrap();
        let snap_msg = ServerMsg::StateSnapshot {
            tick: battle.tick(),
            round: battle.round_number(),
            state_bytes: battle.to_state_bytes(),
            active_pings: vec![ping],
        };
        let dec_snap = ServerMsg::decode(&snap_msg.encode()).unwrap();
        assert_eq!(dec_snap, snap_msg);
        if let ServerMsg::StateSnapshot { state_bytes, .. } = dec_snap {
            let restored = Battle::from_state_bytes(&state_bytes).unwrap();
            assert_eq!(restored.state_checksum(), battle.state_checksum());
        }
    }
}
