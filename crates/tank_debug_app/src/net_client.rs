//! 纯净 4399 v4.0 非阻塞桌面联机客户端与确定性会话状态机。

use std::io;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tank_core::{Battle, Hit, TankInput};
use tank_net::{
    decode_input_byte, encode_input_byte, ClientMsg, HostAction, LobbySeat, RoomConfig, SeatRole,
    ServerMsg,
};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::Message;

const PING_INTERVAL_MS: u64 = 1000;
const CHECKSUM_INTERVAL_TICKS: u64 = 25;
const SOCKET_READ_TIMEOUT: Duration = Duration::from_millis(3);
const SOCKET_WRITE_TIMEOUT: Duration = Duration::from_millis(1000);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetConfig {
    pub url: String,
    pub room_id: String,
    pub player_name: String,
    pub role: SeatRole,
    pub host_auto_start: bool,
    pub add_laika_count: u8,
    pub reconnect_token: Option<u64>,
    pub host_seed: Option<u64>,
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            url: "ws://127.0.0.1:18080".to_string(),
            room_id: "lobby".to_string(),
            player_name: "Player".to_string(),
            role: SeatRole::Human,
            host_auto_start: false,
            add_laika_count: 0,
            reconnect_token: None,
            host_seed: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum NetEvent {
    Connected,
    Message(ServerMsg),
    Disconnected(String),
    DecodeError(String),
}

/// 独立后台线程驱动的 WebSocket 传输层：渲染主循环只通过 `try_recv()` 非阻塞收包。
pub struct NetTransport {
    tx: Sender<ClientMsg>,
    rx: Receiver<NetEvent>,
    _io_thread: Option<JoinHandle<()>>,
}

impl NetTransport {
    pub fn connect(url: String) -> Self {
        let (out_tx, out_rx) = mpsc::channel::<ClientMsg>();
        let (ev_tx, ev_rx) = mpsc::channel::<NetEvent>();
        let handle = thread::Builder::new()
            .name("tank-net-io".to_string())
            .spawn(move || io_thread_main(url, out_rx, ev_tx))
            .ok();
        Self {
            tx: out_tx,
            rx: ev_rx,
            _io_thread: handle,
        }
    }

    pub fn send(&self, msg: ClientMsg) -> bool {
        self.tx.send(msg).is_ok()
    }

    pub fn try_recv(&self) -> Option<NetEvent> {
        self.rx.try_recv().ok()
    }
}

fn io_thread_main(url: String, out_rx: Receiver<ClientMsg>, ev_tx: Sender<NetEvent>) {
    let (mut ws, _) = match tungstenite::connect(&url) {
        Ok(pair) => pair,
        Err(err) => {
            let _ = ev_tx.send(NetEvent::Disconnected(format!("连接失败: {err}")));
            return;
        }
    };

    if let MaybeTlsStream::Plain(tcp) = ws.get_mut() {
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(SOCKET_READ_TIMEOUT));
        let _ = tcp.set_write_timeout(Some(SOCKET_WRITE_TIMEOUT));
    }

    if ev_tx.send(NetEvent::Connected).is_err() {
        let _ = ws.close(None);
        return;
    }

    loop {
        loop {
            match out_rx.try_recv() {
                Ok(msg) => {
                    if let Err(err) = ws.send(Message::Binary(msg.encode())) {
                        let _ = ev_tx.send(NetEvent::Disconnected(format!("发送失败: {err}")));
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    return;
                }
            }
        }

        match ws.read() {
            Ok(Message::Binary(data)) => match ServerMsg::decode(&data) {
                Ok(msg) => {
                    if ev_tx.send(NetEvent::Message(msg)).is_err() {
                        let _ = ws.close(None);
                        return;
                    }
                }
                Err(err) => {
                    let _ = ev_tx.send(NetEvent::DecodeError(err.to_string()));
                }
            },
            Ok(Message::Ping(payload)) => {
                if let Err(err) = ws.send(Message::Pong(payload)) {
                    let _ = ev_tx.send(NetEvent::Disconnected(format!("Pong失败: {err}")));
                    return;
                }
            }
            Ok(Message::Pong(_) | Message::Text(_) | Message::Frame(_)) => {}
            Ok(Message::Close(_)) => {
                let _ = ev_tx.send(NetEvent::Disconnected("服务端关闭了连接".to_string()));
                return;
            }
            Err(tungstenite::Error::Io(ref err))
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                let _ = ev_tx.send(NetEvent::Disconnected("连接已关闭".to_string()));
                return;
            }
            Err(err) => {
                let _ = ev_tx.send(NetEvent::Disconnected(format!("读取失败: {err}")));
                return;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Lobby,
    InMatch,
    Disconnected,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionUpdate {
    pub battle_reset: bool,
    pub tick_advanced: bool,
    pub snapshot_restored: bool,
    pub lobby_changed: bool,
    pub error_received: bool,
}

/// 纯确定性 4399 联机会话状态机（无线程/无 Socket 依赖，可直接单测）。
pub struct NetSession {
    config: NetConfig,
    state: ConnectionState,
    reconnect_token: Option<u64>,
    your_slot: Option<u8>,
    is_host: bool,
    room_id: String,
    room_config: RoomConfig,
    seats: Vec<LobbySeat>,
    battle: Option<Battle>,
    hits_scratch: Vec<Hit>,
    inputs_scratch: Vec<TankInput>,
    last_tick_inputs: Vec<TankInput>,
    outbox: Vec<ClientMsg>,
    ticks_processed: u64,
    snapshots_applied: u64,
    desync_count: u64,
    rtt_ms: Option<u64>,
    last_ping_ms: Option<u64>,
    last_checksum_tick: u64,
    host_auto_sent: bool,
    last_error: Option<String>,
    last_disconnect_reason: Option<String>,
}

impl NetSession {
    pub fn new(config: NetConfig) -> Self {
        let room_id = config.room_id.clone();
        let reconnect_token = config.reconnect_token;
        Self {
            config,
            state: ConnectionState::Connecting,
            reconnect_token,
            your_slot: None,
            is_host: false,
            room_id,
            room_config: RoomConfig::default(),
            seats: Vec::new(),
            battle: None,
            hits_scratch: Vec::new(),
            inputs_scratch: Vec::new(),
            last_tick_inputs: Vec::new(),
            outbox: Vec::new(),
            ticks_processed: 0,
            snapshots_applied: 0,
            desync_count: 0,
            rtt_ms: None,
            last_ping_ms: None,
            last_checksum_tick: 0,
            host_auto_sent: false,
            last_error: None,
            last_disconnect_reason: None,
        }
    }

    pub fn on_connected(&mut self) {
        self.state = ConnectionState::Connecting;
        self.last_disconnect_reason = None;
        self.outbox.push(ClientMsg::JoinRoom {
            room_id: self.config.room_id.clone(),
            player_name: self.config.player_name.clone(),
            role: self.config.role,
            reconnect_token: self.reconnect_token,
        });
    }

    pub fn on_disconnected(&mut self, reason: String) {
        self.state = ConnectionState::Disconnected;
        self.last_disconnect_reason = Some(reason);
    }

    pub fn handle_server_msg(&mut self, msg: ServerMsg, now_ms: u64) -> SessionUpdate {
        let mut update = SessionUpdate::default();
        match msg {
            ServerMsg::Welcome {
                client_id: _,
                reconnect_token,
                your_slot,
                is_host,
                room_id,
                config,
                seats,
            } => {
                self.reconnect_token = Some(reconnect_token);
                self.config.reconnect_token = Some(reconnect_token);
                self.your_slot = your_slot;
                self.is_host = is_host;
                self.room_id = room_id;
                self.room_config = config;
                self.seats = seats;
                self.state = if self.battle.is_some() {
                    ConnectionState::InMatch
                } else {
                    ConnectionState::Lobby
                };
                update.lobby_changed = true;
                if is_host && !self.host_auto_sent {
                    self.host_auto_sent = true;
                    for _ in 0..self.config.add_laika_count {
                        self.outbox.push(ClientMsg::HostCommand(HostAction::AddLaika));
                    }
                    if self.config.host_auto_start {
                        self.outbox.push(ClientMsg::HostCommand(HostAction::StartMatch {
                            seed: self.config.host_seed,
                        }));
                    }
                }
            }
            ServerMsg::LobbyUpdate {
                host_slot,
                config,
                seats,
            } => {
                self.room_config = config;
                self.seats = seats;
                self.is_host = self.your_slot.is_some() && self.your_slot == host_slot;
                update.lobby_changed = true;
            }
            ServerMsg::MatchStart(info) => {
                match Battle::new_configured_round(
                    usize::from(info.tank_count),
                    info.options,
                    info.fixed_maze,
                    info.seed,
                    info.spread_spawns,
                    info.team_2v2,
                ) {
                    Ok(mut battle) => {
                        battle.set_brawl_shield(info.brawl_mode);
                        self.your_slot = info.your_slot;
                        self.battle = Some(battle);
                        self.state = ConnectionState::InMatch;
                        self.ticks_processed = 0;
                        self.last_checksum_tick = 0;
                        self.last_tick_inputs.clear();
                        self.hits_scratch.clear();
                        update.battle_reset = true;
                    }
                    Err(err) => {
                        self.last_error = Some(format!("初始化联机对局失败: {err}"));
                        update.error_received = true;
                    }
                }
            }
            ServerMsg::TickBroadcast(frame) => {
                let Some(battle) = self.battle.as_mut() else {
                    self.outbox.push(ClientMsg::RequestSnapshot { from_tick: 0 });
                    return update;
                };
                let expected = battle.tick() + 1;
                if frame.tick == expected {
                    let tank_count = battle.tanks().len();
                    self.inputs_scratch.clear();
                    self.inputs_scratch.reserve(tank_count);
                    for idx in 0..tank_count {
                        let byte = frame.inputs.get(idx).copied().unwrap_or(0);
                        self.inputs_scratch.push(decode_input_byte(byte));
                    }
                    match battle.step_into(&self.inputs_scratch, &mut self.hits_scratch) {
                        Ok(_) => {
                            self.ticks_processed += 1;
                            self.last_tick_inputs.clear();
                            self.last_tick_inputs.extend_from_slice(&self.inputs_scratch);
                            update.tick_advanced = true;
                            if let Some(server_cs) = frame.server_checksum {
                                let local_cs = battle.state_checksum();
                                if local_cs != server_cs {
                                    self.desync_count += 1;
                                    self.outbox.push(ClientMsg::RequestSnapshot {
                                        from_tick: battle.tick(),
                                    });
                                }
                            }
                        }
                        Err(err) => {
                            self.desync_count += 1;
                            self.last_error = Some(format!("步进异常: {err}"));
                            self.outbox.push(ClientMsg::RequestSnapshot {
                                from_tick: battle.tick(),
                            });
                            update.error_received = true;
                        }
                    }
                } else if frame.tick > expected {
                    self.desync_count += 1;
                    self.outbox.push(ClientMsg::RequestSnapshot {
                        from_tick: battle.tick(),
                    });
                }
            }
            ServerMsg::StateSnapshot { tick, state_bytes } => {
                match Battle::from_state_bytes(&state_bytes) {
                    Ok(battle) => {
                        self.last_checksum_tick = battle.tick();
                        self.battle = Some(battle);
                        self.state = ConnectionState::InMatch;
                        self.snapshots_applied += 1;
                        self.last_tick_inputs.clear();
                        self.hits_scratch.clear();
                        update.snapshot_restored = true;
                    }
                    Err(err) => {
                        self.last_error = Some(format!("状态快照还原失败(tick {tick}): {err}"));
                        update.error_received = true;
                    }
                }
            }
            ServerMsg::Pong {
                client_time_ms,
                server_tick: _,
            } => {
                let sample = now_ms.saturating_sub(client_time_ms);
                self.rtt_ms = Some(match self.rtt_ms {
                    Some(prev) => (prev * 3 + sample + 2) / 4,
                    None => sample,
                });
            }
            ServerMsg::Error { code, message } => {
                self.last_error = Some(format!("[{code}] {message}"));
                update.error_received = true;
            }
        }
        update
    }

    pub fn poll_periodic_ping(&mut self, now_ms: u64) {
        if !matches!(self.state, ConnectionState::Lobby | ConnectionState::InMatch) {
            return;
        }
        let due = self
            .last_ping_ms
            .map_or(true, |prev| now_ms.saturating_sub(prev) >= PING_INTERVAL_MS);
        if due {
            self.last_ping_ms = Some(now_ms);
            self.outbox.push(ClientMsg::Ping {
                client_time_ms: now_ms,
            });
        }
    }

    pub fn send_local_input(&mut self, input: TankInput) {
        if self.state != ConnectionState::InMatch || self.config.role == SeatRole::Spectator {
            return;
        }
        let Some(battle) = &self.battle else {
            return;
        };
        let current_tick = battle.tick();
        let client_checksum = if current_tick > 0
            && current_tick % CHECKSUM_INTERVAL_TICKS == 0
            && current_tick != self.last_checksum_tick
        {
            self.last_checksum_tick = current_tick;
            Some(battle.state_checksum())
        } else {
            None
        };
        self.outbox.push(ClientMsg::InputTick {
            tick: current_tick + 1,
            input_byte: encode_input_byte(input),
            client_checksum,
        });
    }

    pub fn send_host_action(&mut self, action: HostAction) -> bool {
        if !self.is_host {
            return false;
        }
        self.outbox.push(ClientMsg::HostCommand(action));
        true
    }

    pub fn drain_outbox(&mut self) -> Vec<ClientMsg> {
        std::mem::take(&mut self.outbox)
    }

    pub fn battle(&self) -> Option<&Battle> {
        self.battle.as_ref()
    }

    pub fn your_slot(&self) -> Option<u8> {
        self.your_slot
    }

    pub fn seats(&self) -> &[LobbySeat] {
        &self.seats
    }

    pub fn room_config(&self) -> RoomConfig {
        self.room_config
    }

    pub fn last_tick_hits(&self) -> &[Hit] {
        &self.hits_scratch
    }

    pub fn last_tick_inputs(&self) -> &[TankInput] {
        &self.last_tick_inputs
    }

    pub fn take_last_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    pub fn in_match(&self) -> bool {
        self.state == ConnectionState::InMatch && self.battle.is_some()
    }

    pub fn is_disconnected(&self) -> bool {
        self.state == ConnectionState::Disconnected
    }

    pub fn is_connected_ready(&self) -> bool {
        matches!(self.state, ConnectionState::Lobby | ConnectionState::InMatch)
    }

    pub fn ticks_processed(&self) -> u64 {
        self.ticks_processed
    }

    #[cfg(test)]
    pub fn snapshots_applied(&self) -> u64 {
        self.snapshots_applied
    }

    #[cfg(test)]
    pub fn desync_count(&self) -> u64 {
        self.desync_count
    }

    #[cfg(test)]
    pub fn rtt_ms(&self) -> Option<u64> {
        self.rtt_ms
    }

    #[cfg(test)]
    pub fn reconnect_token(&self) -> Option<u64> {
        self.reconnect_token
    }

    pub fn window_title(&self, pacing_label: &str, muted: bool) -> String {
        let rtt = self
            .rtt_ms
            .map(|ms| format!("RTT {ms}ms"))
            .unwrap_or_else(|| "RTT --".to_string());
        let sound = if muted { "静音" } else { "音效开" };
        match self.state {
            ConnectionState::Connecting => {
                format!(
                    "坦克对战 [联机 {} | 连接中... | {pacing_label}] [{sound}]",
                    self.room_id
                )
            }
            ConnectionState::Lobby => {
                let occupied = self.seats.iter().filter(|s| s.occupied).count();
                let cap = usize::from(self.room_config.max_tanks).max(occupied);
                let hint = if self.is_host {
                    "[按B加Laika / Enter开局]"
                } else {
                    "[等待房主开局]"
                };
                format!(
                    "坦克对战 [联机 {} | 大厅 {occupied}/{cap} | {rtt} | {pacing_label}] {hint} [{sound}] | F4帧率 U静音",
                    self.room_id
                )
            }
            ConnectionState::InMatch => {
                let sync = if self.desync_count == 0 {
                    "Sync OK".to_string()
                } else if self.snapshots_applied > 0 {
                    format!("Sync 自愈({})", self.snapshots_applied)
                } else {
                    format!("Sync 同步中({})", self.desync_count)
                };
                let seat_tag = if self.config.role == SeatRole::Spectator {
                    "观战".to_string()
                } else if self.config.role == SeatRole::BotBridge {
                    match self.your_slot {
                        Some(slot) => format!("Bot桥 P{}", slot + 1),
                        None => "Bot桥".to_string(),
                    }
                } else if let Some(slot) = self.your_slot {
                    format!("P{}", slot + 1)
                } else {
                    "观战".to_string()
                };
                let host_hint = if self.is_host { " R重开" } else { "" };
                format!(
                    "坦克对战 [联机 {} | {rtt} | {pacing_label} | {sync}] [{seat_tag}] [{sound}] | F4帧率 V皮肤 U静音{host_hint}",
                    self.room_id
                )
            }
            ConnectionState::Disconnected => {
                let reason = self
                    .last_disconnect_reason
                    .as_deref()
                    .unwrap_or("连接断开");
                format!(
                    "坦克对战 [联机 {} | 已断开: {reason} | {pacing_label}]",
                    self.room_id
                )
            }
        }
    }

    pub fn headless_summary_json(&self) -> String {
        let status = match self.state {
            ConnectionState::Lobby | ConnectionState::InMatch => "CONNECTED",
            ConnectionState::Disconnected => {
                if self.ticks_processed > 0 {
                    "CONNECTED"
                } else {
                    "DISCONNECTED"
                }
            }
            ConnectionState::Connecting => "CONNECTING",
        };
        let ticks = self
            .battle
            .as_ref()
            .map_or(self.ticks_processed, Battle::tick);
        let checksum = self.battle.as_ref().map_or(0, Battle::state_checksum);
        format!(
            "{{\"status\":\"{}\",\"room\":\"{}\",\"ticks\":{},\"checksum\":\"0x{:016x}\",\"snapshots\":{},\"desyncs\":{},\"rtt_ms\":{}}}",
            status,
            escape_json_str(&self.room_id),
            ticks,
            checksum,
            self.snapshots_applied,
            self.desync_count,
            self.rtt_ms.unwrap_or(0),
        )
    }
}

pub fn merge_p1_online_input(wasd: TankInput, arrows: TankInput) -> TankInput {
    TankInput {
        forward: wasd.forward || arrows.forward,
        backward: wasd.backward || arrows.backward,
        left: wasd.left || arrows.left,
        right: wasd.right || arrows.right,
        fire: wasd.fire || arrows.fire,
    }
}

fn escape_json_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_net::{MatchStartInfo, TickFrame};

    fn sample_match_start(seed: u64, tank_count: u8) -> MatchStartInfo {
        MatchStartInfo {
            seed,
            tank_count,
            fixed_maze: None,
            options: RoomConfig::default().to_battle_options(),
            seat_names: (0..tank_count).map(|i| format!("P{}", i + 1)).collect(),
            your_slot: Some(0),
            brawl_mode: false,
            spread_spawns: false,
            team_2v2: false,
        }
    }

    fn scripted_inputs(tick: u64, count: usize) -> Vec<TankInput> {
        (0..count)
            .map(|id| {
                let phase = (tick + (id as u64) * 7) % 16;
                TankInput {
                    forward: phase < 8,
                    backward: phase >= 12,
                    left: phase % 4 == 1,
                    right: phase % 4 == 3,
                    fire: phase == 2 || phase == 10,
                }
            })
            .collect()
    }

    #[test]
    fn match_start_and_tick_broadcast_stay_bit_exact_with_server() {
        let info = sample_match_start(0x4399_2026, 3);
        let mut server = Battle::new_random_round_with_options(
            usize::from(info.tank_count),
            info.options,
            info.fixed_maze,
            info.seed,
        )
        .unwrap();

        let mut session = NetSession::new(NetConfig::default());
        let upd = session.handle_server_msg(ServerMsg::MatchStart(info.clone()), 0);
        assert!(upd.battle_reset);
        assert!(session.in_match());
        assert_eq!(
            session.battle().unwrap().state_checksum(),
            server.state_checksum()
        );

        let mut hits = Vec::new();
        for tick in 1..=60 {
            let inputs = scripted_inputs(tick, 3);
            let encoded: Vec<u8> = inputs.iter().copied().map(encode_input_byte).collect();
            server.step_into(&inputs, &mut hits).unwrap();
            let server_checksum = (tick % 25 == 0).then(|| server.state_checksum());

            let step_upd = session.handle_server_msg(
                ServerMsg::TickBroadcast(TickFrame {
                    tick,
                    inputs: encoded,
                    server_checksum,
                }),
                tick * 40,
            );
            assert!(step_upd.tick_advanced);
            assert_eq!(session.battle().unwrap().tick(), server.tick());
            assert_eq!(
                session.battle().unwrap().state_checksum(),
                server.state_checksum()
            );
        }
        assert_eq!(session.desync_count(), 0);
        assert_eq!(session.snapshots_applied(), 0);
        assert!(session.drain_outbox().is_empty());
        assert_eq!(session.ticks_processed(), 60);
    }

    #[test]
    fn checksum_mismatch_and_missed_ticks_trigger_snapshot_self_heal() {
        let info = sample_match_start(0xBEEF_4399, 2);
        let mut server = Battle::new_random_round_with_options(
            usize::from(info.tank_count),
            info.options,
            info.fixed_maze,
            info.seed,
        )
        .unwrap();

        let mut session = NetSession::new(NetConfig::default());
        session.handle_server_msg(ServerMsg::MatchStart(info), 0);

        let mut hits = Vec::new();
        for tick in 1..=5 {
            let inputs = scripted_inputs(tick, 2);
            let encoded: Vec<u8> = inputs.iter().copied().map(encode_input_byte).collect();
            server.step_into(&inputs, &mut hits).unwrap();
            let server_checksum = if tick == 5 {
                Some(server.state_checksum() ^ 0xDEAD_BEEF)
            } else {
                None
            };
            session.handle_server_msg(
                ServerMsg::TickBroadcast(TickFrame {
                    tick,
                    inputs: encoded,
                    server_checksum,
                }),
                tick * 40,
            );
        }

        assert_eq!(session.desync_count(), 1);
        assert_eq!(
            session.drain_outbox(),
            vec![ClientMsg::RequestSnapshot { from_tick: 5 }]
        );

        let snap_upd = session.handle_server_msg(
            ServerMsg::StateSnapshot {
                tick: server.tick(),
                state_bytes: server.to_state_bytes(),
            },
            220,
        );
        assert!(snap_upd.snapshot_restored);
        assert_eq!(session.snapshots_applied(), 1);
        assert_eq!(
            session.battle().unwrap().state_checksum(),
            server.state_checksum()
        );

        // Advance server 4 ticks without delivering ticks 6..=8, then deliver tick 9.
        let mut tick9_encoded = Vec::new();
        for tick in 6..=9 {
            let inputs = scripted_inputs(tick, 2);
            tick9_encoded = inputs.iter().copied().map(encode_input_byte).collect();
            server.step_into(&inputs, &mut hits).unwrap();
        }
        let skip_upd = session.handle_server_msg(
            ServerMsg::TickBroadcast(TickFrame {
                tick: 9,
                inputs: tick9_encoded,
                server_checksum: Some(server.state_checksum()),
            }),
            360,
        );
        assert!(!skip_upd.tick_advanced);
        assert_eq!(session.desync_count(), 2);
        assert_eq!(
            session.drain_outbox(),
            vec![ClientMsg::RequestSnapshot { from_tick: 5 }]
        );

        // Apply self-heal snapshot at tick 9, then verify tick 10 resumes bit-exact.
        session.handle_server_msg(
            ServerMsg::StateSnapshot {
                tick: server.tick(),
                state_bytes: server.to_state_bytes(),
            },
            380,
        );
        assert_eq!(session.snapshots_applied(), 2);
        assert_eq!(session.battle().unwrap().tick(), 9);
        assert_eq!(
            session.battle().unwrap().state_checksum(),
            server.state_checksum()
        );

        let inputs10 = scripted_inputs(10, 2);
        let encoded10: Vec<u8> = inputs10.iter().copied().map(encode_input_byte).collect();
        server.step_into(&inputs10, &mut hits).unwrap();
        let next_upd = session.handle_server_msg(
            ServerMsg::TickBroadcast(TickFrame {
                tick: 10,
                inputs: encoded10,
                server_checksum: Some(server.state_checksum()),
            }),
            420,
        );
        assert!(next_upd.tick_advanced);
        assert_eq!(session.desync_count(), 2);
        assert_eq!(
            session.battle().unwrap().state_checksum(),
            server.state_checksum()
        );
    }

    #[test]
    fn pong_updates_rtt_and_periodic_client_checksum_fires_every_25_ticks() {
        let info = sample_match_start(0x1234, 2);
        let mut server = Battle::new_random_round_with_options(
            usize::from(info.tank_count),
            info.options,
            info.fixed_maze,
            info.seed,
        )
        .unwrap();

        let mut session = NetSession::new(NetConfig {
            room_id: "room4399".to_string(),
            ..NetConfig::default()
        });
        session.handle_server_msg(ServerMsg::MatchStart(info), 0);

        session.poll_periodic_ping(0);
        session.poll_periodic_ping(500);
        session.poll_periodic_ping(1000);
        assert_eq!(
            session.drain_outbox(),
            vec![
                ClientMsg::Ping { client_time_ms: 0 },
                ClientMsg::Ping {
                    client_time_ms: 1000
                },
            ]
        );

        session.handle_server_msg(
            ServerMsg::Pong {
                client_time_ms: 1000,
                server_tick: 1,
            },
            1012,
        );
        assert_eq!(session.rtt_ms(), Some(12));
        let title = session.window_title("90Hz插值", false);
        assert!(
            title.contains("[联机 room4399 | RTT 12ms | 90Hz插值 | Sync OK]"),
            "unexpected title: {title}"
        );

        session.handle_server_msg(
            ServerMsg::Pong {
                client_time_ms: 2000,
                server_tick: 25,
            },
            2020,
        );
        assert_eq!(session.rtt_ms(), Some(14));

        let mut hits = Vec::new();
        let mut checksum_ticks = Vec::new();
        for tick in 1..=55 {
            let inputs = scripted_inputs(tick, 2);
            let encoded: Vec<u8> = inputs.iter().copied().map(encode_input_byte).collect();
            server.step_into(&inputs, &mut hits).unwrap();
            session.handle_server_msg(
                ServerMsg::TickBroadcast(TickFrame {
                    tick,
                    inputs: encoded,
                    server_checksum: None,
                }),
                tick * 40,
            );
            session.send_local_input(inputs[0]);
            for msg in session.drain_outbox() {
                if let ClientMsg::InputTick {
                    tick: sent_tick,
                    client_checksum: Some(cs),
                    ..
                } = msg
                {
                    assert_eq!(cs, server.state_checksum());
                    checksum_ticks.push(sent_tick - 1);
                }
            }
        }
        assert_eq!(checksum_ticks, vec![25, 50]);

        let json = session.headless_summary_json();
        assert!(json.contains("\"status\":\"CONNECTED\""));
        assert!(json.contains("\"room\":\"room4399\""));
        assert!(json.contains("\"ticks\":55"));
        assert!(json.contains("\"rtt_ms\":14"));
        assert!(!json.contains('\n'));
    }

    #[test]
    fn host_auto_start_adds_laika_and_starts_match() {
        let mut host_session = NetSession::new(NetConfig {
            room_id: "hostroom".to_string(),
            player_name: "Host".to_string(),
            host_auto_start: true,
            add_laika_count: 2,
            ..NetConfig::default()
        });
        host_session.on_connected();
        assert_eq!(
            host_session.drain_outbox(),
            vec![ClientMsg::JoinRoom {
                room_id: "hostroom".to_string(),
                player_name: "Host".to_string(),
                role: SeatRole::Human,
                reconnect_token: None,
            }]
        );

        host_session.handle_server_msg(
            ServerMsg::Welcome {
                client_id: 1,
                reconnect_token: 99,
                your_slot: Some(0),
                is_host: true,
                room_id: "hostroom".to_string(),
                config: RoomConfig::default(),
                seats: vec![LobbySeat {
                    slot: 0,
                    occupied: true,
                    connected: true,
                    role: SeatRole::Human,
                    ready: true,
                    name: "Host".to_string(),
                }],
            },
            10,
        );
        assert_eq!(
            host_session.drain_outbox(),
            vec![
                ClientMsg::HostCommand(HostAction::AddLaika),
                ClientMsg::HostCommand(HostAction::AddLaika),
                ClientMsg::HostCommand(HostAction::StartMatch { seed: None }),
            ]
        );
        assert!(host_session
            .window_title("60Hz插值", false)
            .contains("[按B加Laika / Enter开局]"));

        // Non-host should never emit host commands even if configured.
        let mut guest = NetSession::new(NetConfig {
            host_auto_start: true,
            add_laika_count: 1,
            ..NetConfig::default()
        });
        guest.handle_server_msg(
            ServerMsg::Welcome {
                client_id: 2,
                reconnect_token: 100,
                your_slot: Some(1),
                is_host: false,
                room_id: "hostroom".to_string(),
                config: RoomConfig::default(),
                seats: vec![],
            },
            10,
        );
        assert!(guest.drain_outbox().is_empty());
        assert!(!guest.send_host_action(HostAction::RestartRound));
    }

    #[test]
    fn reconnect_token_preserved_from_welcome() {
        let mut session = NetSession::new(NetConfig {
            room_id: "reconn".to_string(),
            player_name: "P1".to_string(),
            ..NetConfig::default()
        });
        session.on_connected();
        assert_eq!(
            session.drain_outbox(),
            vec![ClientMsg::JoinRoom {
                room_id: "reconn".to_string(),
                player_name: "P1".to_string(),
                role: SeatRole::Human,
                reconnect_token: None,
            }]
        );

        let token = 0x4399_CAFE_BABE_1234;
        session.handle_server_msg(
            ServerMsg::Welcome {
                client_id: 7,
                reconnect_token: token,
                your_slot: Some(0),
                is_host: true,
                room_id: "reconn".to_string(),
                config: RoomConfig::default(),
                seats: vec![],
            },
            20,
        );
        assert_eq!(session.reconnect_token(), Some(token));

        session.on_disconnected("网络波动".to_string());
        assert!(session.is_disconnected());

        session.on_connected();
        assert_eq!(
            session.drain_outbox(),
            vec![ClientMsg::JoinRoom {
                room_id: "reconn".to_string(),
                player_name: "P1".to_string(),
                role: SeatRole::Human,
                reconnect_token: Some(token),
            }]
        );
    }
}
