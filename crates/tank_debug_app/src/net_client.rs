//! 非阻塞 WebSocket 联机客户端、确定性锁步/快照自愈状态机与模式 A 本地 SDK Bot 远程桥接辅助。

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use tank_arena::protocol::PreparedTickObservation;
use tank_arena::subprocess::SubprocessBot;
use tank_core::{
    Battle, FriendlyFirePolicy, Hit, RenderSnapshot, TankInput, TeamPing, TeamPingBoard, MAX_TANKS,
};
use tank_net::{
    decode_input_byte, encode_input_byte, ClientMsg, HostAction, LobbySeat, MatchStartInfo,
    NetPing, RoomConfig, SeatRole, ServerMsg, TickFrame,
};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::Message;

const CHECKSUM_INTERVAL_TICKS: u64 = 25;
const PING_INTERVAL_MS: u64 = 1000;
const SNAPSHOT_RETRY_TICKS: u64 = 25;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetConfig {
    pub url: String,
    pub room_id: String,
    pub player_name: String,
    pub role: SeatRole,
    pub preferred_team: Option<u8>,
    pub host_auto_start: bool,
    pub add_laika_count: usize,
    pub arena_balanced: bool,
    pub friendly_fire: FriendlyFirePolicy,
    pub max_tanks: u8,
    pub seed: Option<u64>,
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            url: String::new(),
            room_id: "lobby".to_string(),
            player_name: "Player".to_string(),
            role: SeatRole::Human,
            preferred_team: None,
            host_auto_start: false,
            add_laika_count: 0,
            arena_balanced: true,
            friendly_fire: FriendlyFirePolicy::Full,
            max_tanks: 8,
            seed: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetConnectionState {
    Connecting,
    Connected,
    InLobby,
    InMatch,
    Disconnected(String),
}

#[derive(Clone, Debug)]
pub enum NetEvent {
    Connected,
    ServerMsg(ServerMsg),
    Disconnected(String),
}

/// 后台 WebSocket I/O 线程句柄：主渲染循环仅通过非阻塞 `try_recv` 与 `send` 交互，永不阻塞 120Hz 渲染。
pub struct NetTransport {
    tx: Sender<ClientMsg>,
    rx: Receiver<NetEvent>,
}

impl NetTransport {
    pub fn connect(url: String) -> Self {
        let (out_tx, out_rx) = mpsc::channel::<ClientMsg>();
        let (in_tx, in_rx) = mpsc::channel::<NetEvent>();
        thread::Builder::new()
            .name("tank-net-ws".to_string())
            .spawn(move || run_ws_thread(url, out_rx, in_tx))
            .expect("spawn tank-net-ws thread");
        Self {
            tx: out_tx,
            rx: in_rx,
        }
    }

    pub fn send(&self, msg: ClientMsg) -> bool {
        self.tx.send(msg).is_ok()
    }

    pub fn try_recv(&self) -> Option<NetEvent> {
        self.rx.try_recv().ok()
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Result<NetEvent, RecvTimeoutError> {
        self.rx.recv_timeout(timeout)
    }
}

fn is_transient_io(err: &tungstenite::Error) -> bool {
    match err {
        tungstenite::Error::Io(io_err) => {
            matches!(
                io_err.kind(),
                ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
            )
        }
        _ => false,
    }
}

fn run_ws_thread(url: String, out_rx: Receiver<ClientMsg>, in_tx: Sender<NetEvent>) {
    let (mut ws, _resp) = match tungstenite::connect(&url) {
        Ok(pair) => pair,
        Err(err) => {
            let _ = in_tx.send(NetEvent::Disconnected(format!("连接失败: {err}")));
            return;
        }
    };

    // 短读超时 + TCP_NODELAY：既保证低延迟收发，又避免阻塞写半包破坏帧边界。
    match ws.get_mut() {
        MaybeTlsStream::Plain(tcp) => {
            let _ = tcp.set_nodelay(true);
            let _ = tcp.set_read_timeout(Some(Duration::from_millis(3)));
            let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
        }
        #[allow(unreachable_patterns)]
        _ => {}
    }

    if in_tx.send(NetEvent::Connected).is_err() {
        let _ = ws.close(None);
        return;
    }

    loop {
        // 1. 立即发送所有待出站消息
        loop {
            match out_rx.try_recv() {
                Ok(msg) => {
                    let payload = msg.encode();
                    if let Err(err) = ws.send(Message::Binary(payload)) {
                        let _ = in_tx.send(NetEvent::Disconnected(format!("发送失败: {err}")));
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

        // 2. 读取服务端入站帧（超时 3ms 自动返回循环检查出站队列）
        match ws.read() {
            Ok(Message::Binary(data)) => match ServerMsg::decode(&data) {
                Ok(server_msg) => {
                    if in_tx.send(NetEvent::ServerMsg(server_msg)).is_err() {
                        let _ = ws.close(None);
                        return;
                    }
                }
                Err(err) => {
                    let _ = in_tx.send(NetEvent::Disconnected(format!("协议解码失败: {err}")));
                    let _ = ws.close(None);
                    return;
                }
            },
            Ok(Message::Ping(payload)) => {
                if let Err(err) = ws.send(Message::Pong(payload)) {
                    let _ = in_tx.send(NetEvent::Disconnected(format!("Pong 发送失败: {err}")));
                    return;
                }
            }
            Ok(Message::Close(frame)) => {
                let reason = frame
                    .map(|f| f.reason.into_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "服务端关闭连接".to_string());
                let _ = in_tx.send(NetEvent::Disconnected(reason));
                return;
            }
            Ok(Message::Pong(_) | Message::Text(_) | Message::Frame(_)) => {}
            Err(err) if is_transient_io(&err) => {}
            Err(err) => {
                let _ = in_tx.send(NetEvent::Disconnected(format!("连接中断: {err}")));
                return;
            }
        }
    }
}

/// 单次事件处理产生的状态变更摘要，供主循环驱动画面插值、击杀播报与本地 Bot 决策。
#[derive(Default, Debug)]
pub struct NetStepOutcome {
    pub connected: bool,
    pub lobby_updated: bool,
    pub match_started: bool,
    pub snapshot_restored: bool,
    pub ticked: bool,
    pub hits: Vec<Hit>,
    pub inputs: Vec<TankInput>,
    pub disconnected: Option<String>,
}

/// 联机客户端状态机：纯内存驱动，不直接持有 socket，方便单测与窗口/无头双模式复用。
pub struct NetSession {
    pub config: NetConfig,
    pub state: NetConnectionState,
    pub ever_connected: bool,
    pub client_id: Option<u32>,
    pub is_host: bool,
    pub your_slot: Option<u8>,
    pub room_config: RoomConfig,
    pub seats: Vec<LobbySeat>,
    pub in_match: bool,
    pub battle: Option<Battle>,
    pub bot_names: Vec<String>,
    pub ping_board: TeamPingBoard,
    pub ticks_received: u64,
    pub desync_count: u64,
    pub snapshot_sync_count: u64,
    pub rtt_ms: Option<u32>,
    pub last_server_tick: u64,
    pub last_error: Option<String>,

    outbox: VecDeque<ClientMsg>,
    host_setup_sent: bool,
    host_start_sent: bool,
    pending_snapshot_req_at: Option<u64>,
    last_ping_sent_ms: Option<u64>,
    last_checksum_sent_tick: Option<u64>,
    scratch_hits: Vec<Hit>,
}

impl NetSession {
    pub fn new(config: NetConfig) -> Self {
        let room_config = RoomConfig {
            max_tanks: config.max_tanks.clamp(2, MAX_TANKS as u8),
            arena_balanced: config.arena_balanced,
            friendly_fire: config.friendly_fire,
            ..RoomConfig::default()
        };
        Self {
            config,
            state: NetConnectionState::Connecting,
            ever_connected: false,
            client_id: None,
            is_host: false,
            your_slot: None,
            room_config,
            seats: Vec::new(),
            in_match: false,
            battle: None,
            bot_names: Vec::new(),
            ping_board: TeamPingBoard::new(),
            ticks_received: 0,
            desync_count: 0,
            snapshot_sync_count: 0,
            rtt_ms: None,
            last_server_tick: 0,
            last_error: None,
            outbox: VecDeque::new(),
            host_setup_sent: false,
            host_start_sent: false,
            pending_snapshot_req_at: None,
            last_ping_sent_ms: None,
            last_checksum_sent_tick: None,
            scratch_hits: Vec::with_capacity(8),
        }
    }

    #[cfg(test)]
    pub fn drain_outbox(&mut self) -> Vec<ClientMsg> {
        self.outbox.drain(..).collect()
    }

    pub fn flush_to(&mut self, transport: &NetTransport) -> bool {
        while let Some(msg) = self.outbox.pop_front() {
            if !transport.send(msg) {
                return false;
            }
        }
        true
    }

    pub fn is_disconnected(&self) -> bool {
        matches!(self.state, NetConnectionState::Disconnected(_))
    }

    pub fn handle_event(&mut self, event: NetEvent, now_ms: u64) -> NetStepOutcome {
        let mut out = NetStepOutcome::default();
        match event {
            NetEvent::Connected => {
                self.ever_connected = true;
                self.state = NetConnectionState::Connected;
                out.connected = true;
                self.outbox.push_back(ClientMsg::JoinRoom {
                    room_id: self.config.room_id.clone(),
                    player_name: self.config.player_name.clone(),
                    role: self.config.role,
                    preferred_team: self.config.preferred_team,
                });
                self.last_ping_sent_ms = Some(now_ms);
                self.outbox.push_back(ClientMsg::Ping {
                    client_time_ms: now_ms,
                });
            }
            NetEvent::Disconnected(reason) => {
                self.state = NetConnectionState::Disconnected(reason.clone());
                self.last_error = Some(reason.clone());
                out.disconnected = Some(reason);
            }
            NetEvent::ServerMsg(msg) => self.handle_server_msg(msg, now_ms, &mut out),
        }
        out
    }

    fn handle_server_msg(&mut self, msg: ServerMsg, now_ms: u64, out: &mut NetStepOutcome) {
        match msg {
            ServerMsg::Welcome {
                room_id,
                client_id,
                your_slot,
                is_host,
                config,
            } => {
                self.config.room_id = room_id;
                self.client_id = Some(client_id);
                self.your_slot = your_slot;
                self.is_host = is_host;
                self.room_config = config;
                if !self.in_match {
                    self.state = NetConnectionState::InLobby;
                }
                out.lobby_updated = true;

                // 若分配到席位，主动同步队伍偏好与就绪态
                if self.your_slot.is_some() {
                    self.outbox.push_back(ClientMsg::ConfigureSeat {
                        team: self.config.preferred_team,
                        ready: true,
                    });
                }

                // 房主自动编排（--host-start / --add-laika）
                if is_host && !self.host_setup_sent {
                    self.host_setup_sent = true;
                    let desired = RoomConfig {
                        max_tanks: self.config.max_tanks.clamp(2, MAX_TANKS as u8),
                        arena_balanced: self.config.arena_balanced,
                        friendly_fire: self.config.friendly_fire,
                        delay_ticks: config.delay_ticks,
                        fog_of_war_mode: config.fog_of_war_mode,
                    };
                    if desired != config {
                        self.outbox
                            .push_back(ClientMsg::HostCommand(HostAction::SetConfig(desired)));
                    }
                    if self.config.host_auto_start {
                        for _ in 0..self.config.add_laika_count {
                            self.outbox.push_back(ClientMsg::HostCommand(
                                HostAction::AddLaika { team: None },
                            ));
                        }
                        let expected_seats =
                            usize::from(self.your_slot.is_some()) + self.config.add_laika_count;
                        if expected_seats >= 2 {
                            self.host_start_sent = true;
                            self.outbox
                                .push_back(ClientMsg::HostCommand(HostAction::StartMatch {
                                    seed: self.config.seed,
                                }));
                        }
                    }
                }
            }
            ServerMsg::LobbyUpdate {
                room_id,
                seats,
                in_match,
                config,
            } => {
                self.config.room_id = room_id;
                self.seats = seats;
                self.room_config = config;
                self.in_match = in_match;
                if in_match {
                    self.state = NetConnectionState::InMatch;
                    if self.battle.is_none() {
                        self.request_snapshot_if_needed(0);
                    }
                } else {
                    self.state = NetConnectionState::InLobby;
                    let occupied = self.seats.iter().filter(|s| s.occupied).count();
                    if self.is_host
                        && self.config.host_auto_start
                        && !self.host_start_sent
                        && occupied >= 2
                    {
                        self.host_start_sent = true;
                        self.outbox
                            .push_back(ClientMsg::HostCommand(HostAction::StartMatch {
                                seed: self.config.seed,
                            }));
                    }
                }
                out.lobby_updated = true;
            }
            ServerMsg::MatchStart(info) => self.apply_match_start(info, out),
            ServerMsg::TickBroadcast(frame) => self.apply_tick_broadcast(frame, out),
            ServerMsg::StateSnapshot {
                tick,
                round,
                state_bytes,
                active_pings,
            } => self.apply_state_snapshot(tick, round, &state_bytes, &active_pings, out),
            ServerMsg::Pong {
                client_time_ms,
                server_tick,
            } => {
                self.last_server_tick = server_tick;
                let sample = now_ms
                    .saturating_sub(client_time_ms)
                    .min(u64::from(u32::MAX)) as u32;
                self.rtt_ms = Some(match self.rtt_ms {
                    None => sample,
                    Some(prev) => ((u64::from(prev) * 3 + u64::from(sample) + 2) / 4) as u32,
                });
            }
            ServerMsg::Error { code, message } => {
                self.last_error = Some(format!("[{code}] {message}"));
            }
        }
    }

    fn apply_match_start(&mut self, info: MatchStartInfo, out: &mut NetStepOutcome) {
        match Battle::new_random_round_with_options(
            usize::from(info.tank_count),
            info.options,
            Some(info.maze),
            info.seed,
        ) {
            Ok(battle) => {
                self.your_slot = info.your_slot;
                self.bot_names = if info.bot_names.len() == usize::from(info.tank_count) {
                    info.bot_names
                } else {
                    (0..usize::from(info.tank_count))
                        .map(|i| {
                            info.bot_names
                                .get(i)
                                .cloned()
                                .unwrap_or_else(|| format!("Tank-{}", i + 1))
                        })
                        .collect()
                };
                self.battle = Some(battle);
                self.ping_board = TeamPingBoard::new();
                self.in_match = true;
                self.state = NetConnectionState::InMatch;
                self.pending_snapshot_req_at = None;
                self.last_checksum_sent_tick = None;
                self.last_server_tick = 0;
                out.match_started = true;
            }
            Err(err) => {
                self.last_error = Some(format!("初始化联机战场失败: {err}"));
                self.request_snapshot_if_needed(0);
            }
        }
    }

    fn apply_tick_broadcast(&mut self, frame: TickFrame, out: &mut NetStepOutcome) {
        self.last_server_tick = self.last_server_tick.max(frame.tick);
        let Some(battle) = self.battle.as_mut() else {
            self.request_snapshot_if_needed(0);
            return;
        };

        let cur_tick = battle.tick();
        if frame.tick <= cur_tick {
            return;
        }
        if frame.tick > cur_tick + 1 {
            // 漏帧：向服务端请求权威完整快照自愈
            self.request_snapshot_if_needed(cur_tick);
            return;
        }
        if frame.inputs.len() != battle.tanks().len() {
            self.desync_count += 1;
            self.request_snapshot_if_needed(cur_tick);
            return;
        }

        let inputs: Vec<TankInput> = frame
            .inputs
            .iter()
            .copied()
            .map(decode_input_byte)
            .collect();
        self.scratch_hits.clear();
        if let Err(err) = battle.step_into(&inputs, &mut self.scratch_hits) {
            self.last_error = Some(format!("本地锁步步进失败: {err}"));
            self.desync_count += 1;
            self.request_snapshot_if_needed(cur_tick);
            return;
        }

        self.ticks_received += 1;
        let new_tick = battle.tick();
        self.ping_board.sync(battle.round_number(), new_tick);
        for ping in frame.pings {
            self.ping_board.push(TeamPing::from(ping));
        }

        if let Some(expected) = frame.server_checksum {
            let local_checksum = battle.state_checksum();
            if local_checksum != expected {
                self.desync_count += 1;
                self.request_snapshot_if_needed(new_tick);
            }
        }

        out.ticked = true;
        out.hits.extend_from_slice(&self.scratch_hits);
        out.inputs = inputs;
    }

    fn apply_state_snapshot(
        &mut self,
        tick: u64,
        round: u64,
        state_bytes: &[u8],
        active_pings: &[NetPing],
        out: &mut NetStepOutcome,
    ) {
        match Battle::from_state_bytes(state_bytes) {
            Ok(restored) => {
                let tank_count = restored.tanks().len();
                if self.bot_names.len() != tank_count {
                    let mut names = Vec::with_capacity(tank_count);
                    for slot in 0..tank_count {
                        let fallback = self
                            .seats
                            .iter()
                            .find(|s| usize::from(s.slot) == slot && !s.name.is_empty())
                            .map(|s| s.name.clone())
                            .unwrap_or_else(|| format!("Tank-{}", slot + 1));
                        names.push(fallback);
                    }
                    self.bot_names = names;
                }
                self.battle = Some(restored);
                self.ping_board = TeamPingBoard::new();
                self.ping_board.sync(round, tick);
                for &p in active_pings {
                    self.ping_board.push(TeamPing::from(p));
                }
                self.in_match = true;
                self.state = NetConnectionState::InMatch;
                self.snapshot_sync_count += 1;
                self.pending_snapshot_req_at = None;
                self.last_server_tick = self.last_server_tick.max(tick);
                out.snapshot_restored = true;
            }
            Err(err) => {
                self.last_error = Some(format!("快照反序列化失败: {err}"));
            }
        }
    }

    fn request_snapshot_if_needed(&mut self, from_tick: u64) {
        let should_send = match self.pending_snapshot_req_at {
            None => true,
            Some(prev) => self.last_server_tick.saturating_sub(prev) >= SNAPSHOT_RETRY_TICKS,
        };
        if should_send {
            self.pending_snapshot_req_at = Some(self.last_server_tick);
            self.outbox
                .push_back(ClientMsg::RequestSnapshot { from_tick });
        }
    }

    /// 约每 1 秒发送一次 RTT 探测 Ping。
    pub fn maybe_send_ping(&mut self, now_ms: u64) {
        if matches!(
            self.state,
            NetConnectionState::Connecting | NetConnectionState::Disconnected(_)
        ) {
            return;
        }
        if self
            .last_ping_sent_ms
            .is_none_or(|prev| now_ms.saturating_sub(prev) >= PING_INTERVAL_MS)
        {
            self.last_ping_sent_ms = Some(now_ms);
            self.outbox.push_back(ClientMsg::Ping {
                client_time_ms: now_ms,
            });
        }
    }

    /// 提交当前控制席位的输入帧；每 25 tick 自动附带本地 `state_checksum()` 供服务端校验。
    pub fn queue_input(&mut self, input: TankInput, ping: Option<NetPing>) -> bool {
        if !self.in_match || self.your_slot.is_none() {
            return false;
        }
        let Some(battle) = self.battle.as_ref() else {
            return false;
        };
        let tick = battle.tick();
        let client_checksum = if tick > 0
            && tick % CHECKSUM_INTERVAL_TICKS == 0
            && self.last_checksum_sent_tick != Some(tick)
        {
            self.last_checksum_sent_tick = Some(tick);
            Some(battle.state_checksum())
        } else {
            None
        };
        self.outbox.push_back(ClientMsg::InputTick {
            tick,
            input_byte: encode_input_byte(input),
            ping,
            client_checksum,
        });
        true
    }

    pub fn host_start_match(&mut self, seed: Option<u64>) -> bool {
        if !self.is_host {
            return false;
        }
        self.outbox
            .push_back(ClientMsg::HostCommand(HostAction::StartMatch { seed }));
        true
    }

    pub fn host_add_laika(&mut self, team: Option<u8>) -> bool {
        if !self.is_host {
            return false;
        }
        self.outbox
            .push_back(ClientMsg::HostCommand(HostAction::AddLaika { team }));
        true
    }

    pub fn host_restart_round(&mut self) -> bool {
        if !self.is_host {
            return false;
        }
        self.outbox
            .push_back(ClientMsg::HostCommand(HostAction::RestartRound));
        true
    }

    pub fn occupied_seat_count(&self) -> usize {
        self.seats.iter().filter(|s| s.occupied).count()
    }

    pub fn local_checksum(&self) -> u64 {
        self.battle.as_ref().map_or(0, Battle::state_checksum)
    }

    pub fn local_round(&self) -> u64 {
        self.battle.as_ref().map_or(0, Battle::round_number)
    }

    /// 左侧 Arena HUD 卡片紧凑状态条（适配 150px 宽度）。
    pub fn hud_compact_status(&self) -> String {
        let rtt = self
            .rtt_ms
            .map_or_else(|| "--".to_string(), |ms| format!("{ms}ms"));
        let room: String = self.config.room_id.chars().take(8).collect();
        match &self.state {
            NetConnectionState::Connecting => format!("NET 连接中 | {room}"),
            NetConnectionState::Connected | NetConnectionState::InLobby => {
                format!(
                    "NET {rtt} | 大厅 {}/{}",
                    self.occupied_seat_count(),
                    self.room_config.max_tanks
                )
            }
            NetConnectionState::InMatch => {
                if self.desync_count > 0 {
                    format!("NET {rtt} | S:{}", self.snapshot_sync_count)
                } else {
                    format!("NET {rtt} | {room} | OK")
                }
            }
            NetConnectionState::Disconnected(_) => "NET 已断开".to_string(),
        }
    }

    /// 窗口标题栏详细状态（含房间号、RTT、同步态与房主快捷键提示）。
    pub fn window_title(&self) -> String {
        let rtt = self
            .rtt_ms
            .map_or_else(|| "--ms".to_string(), |ms| format!("{ms}ms"));
        let role_lbl = match self.config.role {
            SeatRole::Human => "Human",
            SeatRole::BotBridge => "BotBridge",
            SeatRole::ServerLaika => "Laika",
            SeatRole::Spectator => "Spectator",
        };
        let sync_lbl = if self.desync_count == 0 {
            "OK".to_string()
        } else {
            format!("Snap:{} Desync:{}", self.snapshot_sync_count, self.desync_count)
        };
        match &self.state {
            NetConnectionState::Connecting => format!(
                "NET 连接中... | Room: {} | Role: {role_lbl}",
                self.config.room_id
            ),
            NetConnectionState::Connected | NetConnectionState::InLobby => {
                let host_hint = if self.is_host {
                    "房主: Enter/Space开局 B加Laika"
                } else {
                    "等待房主开局"
                };
                format!(
                    "NET {rtt} | Room: {} | Lobby {}/{} | {host_hint}",
                    self.config.room_id,
                    self.occupied_seat_count(),
                    self.room_config.max_tanks
                )
            }
            NetConnectionState::InMatch => {
                let host_hint = if self.is_host { " | R重开" } else { "" };
                let slot_lbl = self
                    .your_slot
                    .map_or_else(|| "观战".to_string(), |s| format!("#{}", s + 1));
                format!(
                    "NET {rtt} | Room: {} | Sync: {sync_lbl} | {role_lbl}({slot_lbl}){host_hint}",
                    self.config.room_id
                )
            }
            NetConnectionState::Disconnected(reason) => {
                format!("NET 断开 | Room: {} | {reason}", self.config.room_id)
            }
        }
    }

    /// 输出单行 JSON 摘要，供 `--headless-net` 自动化 E2E 与远程 Bot 守护脚本解析。
    pub fn summary_json(&self) -> String {
        let status = if self.ever_connected {
            "CONNECTED"
        } else {
            "FAILED"
        };
        let role = match self.config.role {
            SeatRole::Human => "Human",
            SeatRole::BotBridge => "BotBridge",
            SeatRole::ServerLaika => "ServerLaika",
            SeatRole::Spectator => "Spectator",
        };
        let slot_json = self
            .your_slot
            .map_or_else(|| "null".to_string(), |s| s.to_string());
        let rtt_json = self
            .rtt_ms
            .map_or_else(|| "null".to_string(), |ms| ms.to_string());
        let room_escaped = self.config.room_id.replace('"', "\\\"");
        format!(
            "{{\"status\":\"{status}\",\"room\":\"{room_escaped}\",\"role\":\"{role}\",\"slot\":{slot_json},\"ticks\":{},\"round\":{},\"checksum\":\"0x{:016x}\",\"snapshots\":{},\"desyncs\":{},\"rtt_ms\":{rtt_json}}}",
            self.ticks_received,
            self.local_round(),
            self.local_checksum(),
            self.snapshot_sync_count,
            self.desync_count
        )
    }
}

/// 模式 A：对单个本机 SDK 子进程 Bot 执行一帧决策（复用团队隔离 `TeamPing` 与严格单调 `(round, tick)` 守卫）。
pub fn decide_bridge_bot(
    bot: &mut SubprocessBot,
    snapshot: &RenderSnapshot,
    active_pings: &[TeamPing],
    timeout_ms: u64,
) -> (TankInput, Option<NetPing>) {
    let prepared = PreparedTickObservation::from_snapshot(snapshot);
    let input = match bot.send_prepared_observation_with_pings(snapshot, &prepared, active_pings) {
        Some(sent_tick) => {
            let sent_at = Instant::now();
            let deadline = sent_at + Duration::from_millis(timeout_ms.max(1));
            bot.recv_action_until(sent_at, deadline, sent_tick)
        }
        None => bot.last_action(),
    };
    let ping = bot.take_pending_ping(snapshot).map(NetPing::from);
    (input, ping)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{BattleOptions, MazeOptions, Point, TeamPingKind};

    fn make_test_match_start(seed: u64, tank_count: u8) -> MatchStartInfo {
        let n = usize::from(tank_count);
        MatchStartInfo {
            seed,
            tank_count,
            maze: MazeOptions::for_arena(n),
            options: BattleOptions::arena(n),
            bot_names: (0..n).map(|i| format!("Bot-{i}")).collect(),
            your_slot: Some(0),
        }
    }

    #[test]
    fn match_start_and_tick_broadcast_stay_bit_exact_with_server() {
        let mut session = NetSession::new(NetConfig {
            url: "ws://127.0.0.1:18080".into(),
            room_id: "test-room".into(),
            player_name: "Alice".into(),
            role: SeatRole::Human,
            ..NetConfig::default()
        });

        // 1. Connected -> JoinRoom + Ping
        let out = session.handle_event(NetEvent::Connected, 1000);
        assert!(out.connected);
        let sent = session.drain_outbox();
        assert!(matches!(sent.first(), Some(ClientMsg::JoinRoom { .. })));
        assert!(matches!(sent.get(1), Some(ClientMsg::Ping { client_time_ms: 1000 })));

        // 2. Build authoritative server Battle and broadcast MatchStart
        let start = make_test_match_start(202604, 4);
        let mut server_battle = Battle::new_random_round_with_options(
            usize::from(start.tank_count),
            start.options,
            Some(start.maze),
            start.seed,
        )
        .unwrap();

        let out = session.handle_event(NetEvent::ServerMsg(ServerMsg::MatchStart(start)), 1010);
        assert!(out.match_started);
        assert_eq!(session.state, NetConnectionState::InMatch);
        assert_eq!(session.local_checksum(), server_battle.state_checksum());

        // 3. Step 30 ticks with varied inputs & periodic server checksum
        let mut server_hits = Vec::new();
        for t in 1..=30u64 {
            let inputs = vec![
                TankInput {
                    forward: t % 2 == 0,
                    right: t % 3 == 0,
                    fire: t % 5 == 0,
                    ..TankInput::default()
                },
                TankInput {
                    backward: t % 4 == 0,
                    left: t % 2 == 1,
                    fire: t % 7 == 0,
                    ..TankInput::default()
                },
                TankInput::default(),
                TankInput {
                    forward: true,
                    ..TankInput::default()
                },
            ];
            server_battle.step_into(&inputs, &mut server_hits).unwrap();
            let raw_inputs: Vec<u8> = inputs.iter().copied().map(encode_input_byte).collect();
            let server_checksum = (t % 25 == 0).then(|| server_battle.state_checksum());
            let frame = TickFrame {
                tick: t,
                inputs: raw_inputs,
                pings: if t == 10 {
                    vec![NetPing {
                        sender: 1,
                        team: 1,
                        tick: t,
                        kind: TeamPingKind::Focus { target: 2 },
                        position: Point::new(100.0, 200.0),
                    }]
                } else {
                    Vec::new()
                },
                server_checksum,
            };
            let out =
                session.handle_event(NetEvent::ServerMsg(ServerMsg::TickBroadcast(frame)), 1010 + t * 40);
            assert!(out.ticked);
            assert_eq!(session.local_checksum(), server_battle.state_checksum());
        }

        assert_eq!(session.ticks_received, 30);
        assert_eq!(session.desync_count, 0);
        assert_eq!(session.snapshot_sync_count, 0);
        assert_eq!(session.ping_board.all().len(), 1);
        assert!(session.drain_outbox().is_empty());
    }

    #[test]
    fn checksum_mismatch_requests_snapshot_and_restores_exact_state() {
        let mut session = NetSession::new(NetConfig::default());
        session.handle_event(NetEvent::Connected, 500);
        session.drain_outbox();

        let start = make_test_match_start(777, 2);
        let mut server_battle = Battle::new_random_round_with_options(
            2,
            start.options,
            Some(start.maze),
            start.seed,
        )
        .unwrap();
        session.handle_event(NetEvent::ServerMsg(ServerMsg::MatchStart(start)), 510);

        // Advance server 5 ticks, but send a deliberately mismatched checksum on tick 1
        let move_fwd = TankInput {
            forward: true,
            fire: true,
            ..TankInput::default()
        };
        let mut hits = Vec::new();
        server_battle
            .step_into(&[move_fwd, TankInput::default()], &mut hits)
            .unwrap();
        let bad_frame = TickFrame {
            tick: 1,
            inputs: vec![encode_input_byte(move_fwd), 0],
            pings: Vec::new(),
            server_checksum: Some(server_battle.state_checksum() ^ 0xDEAD_BEEF),
        };
        session.handle_event(NetEvent::ServerMsg(ServerMsg::TickBroadcast(bad_frame)), 550);
        assert_eq!(session.desync_count, 1);
        let outbox = session.drain_outbox();
        assert!(matches!(
            outbox.as_slice(),
            [ClientMsg::RequestSnapshot { from_tick: 1 }]
        ));

        // Advance server a few more ticks, then send authoritative StateSnapshot
        for _ in 0..4 {
            server_battle
                .step_into(&[move_fwd, TankInput::default()], &mut hits)
                .unwrap();
        }
        let ping = NetPing {
            sender: 0,
            team: 1,
            tick: server_battle.tick(),
            kind: TeamPingKind::MineWarning,
            position: Point::new(50.0, 60.0),
        };
        let snap_msg = ServerMsg::StateSnapshot {
            tick: server_battle.tick(),
            round: server_battle.round_number(),
            state_bytes: server_battle.to_state_bytes(),
            active_pings: vec![ping],
        };
        let out = session.handle_event(NetEvent::ServerMsg(snap_msg), 700);
        assert!(out.snapshot_restored);
        assert_eq!(session.snapshot_sync_count, 1);
        assert_eq!(session.local_checksum(), server_battle.state_checksum());
        assert_eq!(session.battle.as_ref().unwrap().tick(), 5);
        assert_eq!(session.ping_board.all().len(), 1);
    }

    #[test]
    fn missed_ticks_trigger_snapshot_request() {
        let mut session = NetSession::new(NetConfig::default());
        session.handle_event(NetEvent::Connected, 100);
        session.drain_outbox();

        let start = make_test_match_start(888, 2);
        session.handle_event(NetEvent::ServerMsg(ServerMsg::MatchStart(start)), 110);

        // Local is at tick 0, server jumps directly to tick 5
        let jumped = TickFrame {
            tick: 5,
            inputs: vec![0, 0],
            pings: Vec::new(),
            server_checksum: None,
        };
        let out = session.handle_event(NetEvent::ServerMsg(ServerMsg::TickBroadcast(jumped)), 200);
        assert!(!out.ticked);
        assert!(matches!(
            session.drain_outbox().as_slice(),
            [ClientMsg::RequestSnapshot { from_tick: 0 }]
        ));
    }

    #[test]
    fn pong_updates_rtt_and_periodic_client_checksum_fires_every_25_ticks() {
        let mut session = NetSession::new(NetConfig::default());
        session.handle_event(NetEvent::Connected, 1000);
        session.drain_outbox();

        // First Pong sets initial RTT directly
        session.handle_event(
            NetEvent::ServerMsg(ServerMsg::Pong {
                client_time_ms: 1000,
                server_tick: 42,
            }),
            1020,
        );
        assert_eq!(session.rtt_ms, Some(20));
        assert_eq!(session.last_server_tick, 42);

        // Second Pong smooths RTT via EWMA
        session.handle_event(
            NetEvent::ServerMsg(ServerMsg::Pong {
                client_time_ms: 2000,
                server_tick: 67,
            }),
            2040,
        );
        assert_eq!(session.rtt_ms, Some(25));

        // Start match and advance to tick 25 -> queue_input attaches client_checksum once
        let start = make_test_match_start(999, 2);
        session.handle_event(NetEvent::ServerMsg(ServerMsg::MatchStart(start)), 2100);
        for t in 1..=25u64 {
            session.handle_event(
                NetEvent::ServerMsg(ServerMsg::TickBroadcast(TickFrame {
                    tick: t,
                    inputs: vec![0, 0],
                    pings: Vec::new(),
                    server_checksum: None,
                })),
                2100 + t * 40,
            );
        }
        let inp = TankInput {
            forward: true,
            left: true,
            fire: true,
            ..TankInput::default()
        };
        assert!(session.queue_input(inp, None));
        assert!(session.queue_input(inp, None));
        let msgs = session.drain_outbox();
        assert_eq!(msgs.len(), 2);
        match &msgs[0] {
            ClientMsg::InputTick {
                tick,
                input_byte,
                client_checksum,
                ..
            } => {
                assert_eq!(*tick, 25);
                assert_eq!(decode_input_byte(*input_byte), inp);
                assert_eq!(*client_checksum, Some(session.local_checksum()));
            }
            other => panic!("expected InputTick, got {other:?}"),
        }
        match &msgs[1] {
            ClientMsg::InputTick {
                client_checksum, ..
            } => {
                assert_eq!(*client_checksum, None);
            }
            other => panic!("expected InputTick, got {other:?}"),
        }
    }

    #[test]
    fn host_auto_start_adds_laika_and_starts_match() {
        let mut session = NetSession::new(NetConfig {
            url: "ws://127.0.0.1:18080".into(),
            room_id: "auto".into(),
            player_name: "HostBot".into(),
            role: SeatRole::BotBridge,
            host_auto_start: true,
            add_laika_count: 2,
            seed: Some(12345),
            ..NetConfig::default()
        });
        session.handle_event(NetEvent::Connected, 100);
        session.drain_outbox();

        session.handle_event(
            NetEvent::ServerMsg(ServerMsg::Welcome {
                room_id: "auto".into(),
                client_id: 1,
                your_slot: Some(0),
                is_host: true,
                config: RoomConfig::default(),
            }),
            110,
        );
        let msgs = session.drain_outbox();
        let add_count = msgs
            .iter()
            .filter(|m| matches!(m, ClientMsg::HostCommand(HostAction::AddLaika { .. })))
            .count();
        let start_count = msgs
            .iter()
            .filter(|m| {
                matches!(
                    m,
                    ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(12345) })
                )
            })
            .count();
        assert_eq!(add_count, 2);
        assert_eq!(start_count, 1);
    }

    #[test]
    fn input_byte_round_trips_all_control_bits() {
        for raw in 0..32u8 {
            let decoded = decode_input_byte(raw);
            assert_eq!(encode_input_byte(decoded), raw);
        }
    }
}
