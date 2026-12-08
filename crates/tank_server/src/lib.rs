//! Pure-4399 authoritative 25Hz WebSocket + unified HTTP static/API server for TankTrouble.

#![forbid(unsafe_code)]

mod bots;
mod http;
pub mod mods;
pub mod room;
mod telemetry;

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tank_net::{
    decode_client_msg_with_mouse, ClientMsg, CustomMapWire, ServerMsg, DEFAULT_SERVER_PORT,
};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

pub use room::Room;
use room::{run_room, OutboundFrame, RoomCommand};

const CLIENT_OUTBOUND_QUEUE: usize = 512;
const ROOM_COMMAND_QUEUE: usize = 512;
const DEFAULT_MAX_WS_CLIENTS: usize = 256;
const WS_MAX_MESSAGE_SIZE: usize = 64 * 1024;
const WS_MAX_FRAME_SIZE: usize = 64 * 1024;
const WS_MAX_MSGS_PER_SEC: u32 = 150;
const WS_DISCONNECT_MSGS_PER_SEC: u32 = 600;

/// Configuration for the pure-4399 unified HTTP + WebSocket server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    pub bind_addr: String,
    pub max_rooms: usize,
    pub max_ws_clients: usize,
    pub tick_hz: u32,
    pub web_dir: Option<PathBuf>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: format!("0.0.0.0:{DEFAULT_SERVER_PORT}"),
            max_rooms: 64,
            max_ws_clients: DEFAULT_MAX_WS_CLIENTS,
            tick_hz: 25,
            web_dir: None,
        }
    }
}

pub(crate) struct ServerState {
    pub(crate) config: ServerConfig,
    pub(crate) repo_root: PathBuf,
    pub(crate) telemetry: Arc<telemetry::TelemetryStore>,
    active_ws_clients: AtomicUsize,
    next_client_id: AtomicU32,
    next_token_seq: AtomicU64,
    rooms: Mutex<HashMap<String, mpsc::Sender<RoomCommand>>>,
}

impl ServerState {
    fn new(config: ServerConfig) -> Self {
        let repo_root = bots::resolve_repo_root(config.web_dir.as_deref());
        let telemetry = Arc::new(telemetry::TelemetryStore::new(&repo_root));
        Self {
            config,
            repo_root,
            telemetry,
            active_ws_clients: AtomicUsize::new(0),
            next_client_id: AtomicU32::new(1),
            next_token_seq: AtomicU64::new(1),
            rooms: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn active_ws_clients(&self) -> usize {
        self.active_ws_clients.load(Ordering::Relaxed)
    }

    fn try_acquire_ws_slot(&self) -> bool {
        let limit = self.config.max_ws_clients;
        let mut cur = self.active_ws_clients.load(Ordering::Acquire);
        loop {
            if cur >= limit {
                return false;
            }
            match self.active_ws_clients.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(next) => cur = next,
            }
        }
    }

    fn next_client_id(&self) -> u32 {
        self.next_client_id.fetch_add(1, Ordering::Relaxed)
    }

    fn next_reconnect_token(&self, room_id: &str) -> u64 {
        let seq = self.next_token_seq.fetch_add(1, Ordering::Relaxed);
        let mut h = 0xcbf2_9ce4_8422_2325u64 ^ seq.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for &b in room_id.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let tok = h ^ (h >> 31);
        if tok == 0 {
            1
        } else {
            tok
        }
    }

    fn get_or_create_room(
        &self,
        room_id: &str,
    ) -> Result<mpsc::Sender<RoomCommand>, &'static str> {
        let mut rooms = self.rooms.lock().unwrap_or_else(|e| e.into_inner());
        rooms.retain(|_, tx| !tx.is_closed());
        if let Some(existing) = rooms.get(room_id) {
            return Ok(existing.clone());
        }
        if rooms.len() >= self.config.max_rooms {
            return Err("max rooms limit reached");
        }
        let (tx, rx) = mpsc::channel(ROOM_COMMAND_QUEUE);
        tokio::spawn(run_room(
            room_id.to_string(),
            self.config.tick_hz,
            self.repo_root.clone(),
            Arc::clone(&self.telemetry),
            rx,
        ));
        rooms.insert(room_id.to_string(), tx.clone());
        Ok(tx)
    }

    fn remove_closed_room(&self, room_id: &str) {
        let mut rooms = self.rooms.lock().unwrap_or_else(|e| e.into_inner());
        if rooms.get(room_id).map_or(false, |tx| tx.is_closed()) {
            rooms.remove(room_id);
        }
    }

    pub(crate) fn active_room_count(&self) -> usize {
        let mut rooms = self.rooms.lock().unwrap_or_else(|e| e.into_inner());
        rooms.retain(|_, tx| !tx.is_closed());
        rooms.len()
    }
}

/// Handle to a background running `tank_server` instance (primarily for integration tests).
pub struct RunningServer {
    local_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl RunningServer {
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn ws_url(&self) -> String {
        format!("ws://{}", self.local_addr)
    }

    pub fn http_url(&self) -> String {
        format!("http://{}", self.local_addr)
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Bind the configured address and spawn the WebSocket server in the background.
pub async fn spawn_server(config: ServerConfig) -> io::Result<RunningServer> {
    let listener = TcpListener::bind(&config.bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let task = tokio::spawn(async move {
        let _ = serve_listener(listener, config, Some(shutdown_rx)).await;
    });
    Ok(RunningServer {
        local_addr,
        shutdown_tx: Some(shutdown_tx),
        task: Some(task),
    })
}

/// Bind and run the server in the foreground until an unrecoverable error occurs.
pub async fn run_server(config: ServerConfig) -> io::Result<()> {
    let listener = TcpListener::bind(&config.bind_addr).await?;
    let local_addr = listener.local_addr()?;
    match &config.web_dir {
        Some(dir) => println!(
            "tank_server listening on http://{local_addr}/ & ws://{local_addr}/ws (web_dir={}, max_rooms={}, max_ws_clients={}, tick_hz={})",
            dir.display(),
            config.max_rooms,
            config.max_ws_clients,
            config.tick_hz
        ),
        None => println!(
            "tank_server listening on ws://{local_addr} (max_rooms={}, max_ws_clients={}, tick_hz={})",
            config.max_rooms, config.max_ws_clients, config.tick_hz
        ),
    }
    serve_listener(listener, config, None).await
}

async fn serve_listener(
    listener: TcpListener,
    config: ServerConfig,
    mut shutdown_rx: Option<oneshot::Receiver<()>>,
) -> io::Result<()> {
    let state = Arc::new(ServerState::new(config));

    loop {
        tokio::select! {
            _ = async {
                if let Some(rx) = &mut shutdown_rx {
                    let _ = rx.await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                break;
            }
            accepted = listener.accept() => {
                let (stream, _peer) = match accepted {
                    Ok(pair) => pair,
                    Err(err) => {
                        eprintln!("accept error: {err}");
                        continue;
                    }
                };
                let conn_state = Arc::clone(&state);
                tokio::spawn(async move {
                    serve_connection(stream, conn_state).await;
                });
            }
        }
    }

    Ok(())
}

struct WsRateLimiter {
    window_start: tokio::time::Instant,
    count: u32,
    warned_this_window: bool,
}

enum RateLimitAction {
    Allow,
    ThrottleWarn,
    ThrottleSilent,
    Disconnect,
}

impl WsRateLimiter {
    fn new() -> Self {
        Self {
            window_start: tokio::time::Instant::now(),
            count: 0,
            warned_this_window: false,
        }
    }

    fn check(&mut self) -> RateLimitAction {
        let now = tokio::time::Instant::now();
        if now.duration_since(self.window_start) >= Duration::from_secs(1) {
            self.window_start = now;
            self.count = 0;
            self.warned_this_window = false;
        }
        self.count = self.count.saturating_add(1);
        if self.count > WS_DISCONNECT_MSGS_PER_SEC {
            RateLimitAction::Disconnect
        } else if self.count > WS_MAX_MSGS_PER_SEC {
            if !self.warned_this_window {
                self.warned_this_window = true;
                RateLimitAction::ThrottleWarn
            } else {
                RateLimitAction::ThrottleSilent
            }
        } else {
            RateLimitAction::Allow
        }
    }
}

async fn send_disconnect(room_tx: &mpsc::Sender<RoomCommand>, client_id: u32) {
    let cmd = RoomCommand::Disconnect { client_id };
    match room_tx.try_send(cmd) {
        Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => {}
        Err(mpsc::error::TrySendError::Full(cmd)) => {
            let _ = tokio::time::timeout(Duration::from_millis(50), room_tx.send(cmd)).await;
        }
    }
}

async fn serve_connection(mut stream: TcpStream, state: Arc<ServerState>) {
    let _ = stream.set_nodelay(true);
    let mut peek_buf = [0u8; 4096];
    let peeked = match tokio::time::timeout(
        Duration::from_secs(5),
        http::peek_http_head(&stream, &mut peek_buf),
    )
    .await
    {
        Ok(Ok(n)) if n > 0 => n,
        _ => return,
    };

    if !http::is_websocket_upgrade(&peek_buf[..peeked]) {
        http::handle_http_connection(stream, state).await;
        return;
    }

    if !state.try_acquire_ws_slot() {
        let _ = stream
            .write_all(
                b"HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/plain\r\nContent-Length: 19\r\nConnection: close\r\n\r\nserver at capacity\n",
            )
            .await;
        let _ = stream.shutdown().await;
        return;
    }

    struct WsClientGuard(Arc<ServerState>);
    impl Drop for WsClientGuard {
        fn drop(&mut self) {
            self.0.active_ws_clients.fetch_sub(1, Ordering::AcqRel);
        }
    }
    let _ws_guard = WsClientGuard(Arc::clone(&state));

    let ws_config = WebSocketConfig {
        max_message_size: Some(WS_MAX_MESSAGE_SIZE),
        max_frame_size: Some(WS_MAX_FRAME_SIZE),
        ..WebSocketConfig::default()
    };
    let Ok(ws_stream) = tokio_tungstenite::accept_async_with_config(stream, Some(ws_config)).await
    else {
        return;
    };

    let (mut ws_sink, mut ws_read) = ws_stream.split();
    let (out_tx, mut out_rx) = mpsc::channel::<OutboundFrame>(CLIENT_OUTBOUND_QUEUE);

    let writer = tokio::spawn(async move {
        while let Some(frame) = out_rx.recv().await {
            let msg = match frame {
                OutboundFrame::Binary(bytes) => Message::Binary((*bytes).clone()),
                OutboundFrame::Pong(data) => Message::Pong(data),
            };
            if ws_sink.send(msg).await.is_err() {
                break;
            }
        }
        let _ = ws_sink.close().await;
    });

    let client_id = state.next_client_id();
    let mut joined_room: Option<(String, mpsc::Sender<RoomCommand>)> = None;
    let mut rate_limiter = WsRateLimiter::new();

    while let Some(next_msg) = ws_read.next().await {
        match next_msg {
            Ok(Message::Binary(payload)) => {
                match rate_limiter.check() {
                    RateLimitAction::Allow => {}
                    RateLimitAction::ThrottleWarn => {
                        let _ = out_tx.try_send(OutboundFrame::from_msg(&ServerMsg::Error {
                            code: 429,
                            message: "rate limit exceeded".to_string(),
                        }));
                        continue;
                    }
                    RateLimitAction::ThrottleSilent => continue,
                    RateLimitAction::Disconnect => {
                        let _ = out_tx.try_send(OutboundFrame::from_msg(&ServerMsg::Error {
                            code: 429,
                            message: "flood rate limit exceeded".to_string(),
                        }));
                        break;
                    }
                }
                if CustomMapWire::is_client_frame(&payload) {
                    match CustomMapWire::decode_client_set(&payload) {
                        Err(err) => {
                            let _ = out_tx.try_send(OutboundFrame::from_msg(&ServerMsg::Error {
                                code: 400,
                                message: format!("invalid custom map frame: {err}"),
                            }));
                        }
                        Ok(wire) => {
                            if let Some((_, room_tx)) = &joined_room {
                                match room_tx.try_send(RoomCommand::SetCustomMap {
                                    client_id,
                                    custom_map_json: wire.custom_map_json,
                                }) {
                                    Ok(()) => {}
                                    Err(mpsc::error::TrySendError::Full(_)) => {
                                        let _ = out_tx.try_send(OutboundFrame::from_msg(
                                            &ServerMsg::Error {
                                                code: 429,
                                                message: "room command queue full".to_string(),
                                            },
                                        ));
                                    }
                                    Err(mpsc::error::TrySendError::Closed(_)) => {
                                        joined_room = None;
                                        let _ = out_tx.try_send(OutboundFrame::from_msg(
                                            &ServerMsg::Error {
                                                code: 410,
                                                message: "room closed".to_string(),
                                            },
                                        ));
                                    }
                                }
                            } else {
                                let _ = out_tx.try_send(OutboundFrame::from_msg(
                                    &ServerMsg::Error {
                                        code: 400,
                                        message: "must JoinRoom first".to_string(),
                                    },
                                ));
                            }
                        }
                    }
                    continue;
                }
                match decode_client_msg_with_mouse(&payload) {
                    Err(err) => {
                        let _ = out_tx.try_send(OutboundFrame::from_msg(&ServerMsg::Error {
                            code: 400,
                            message: format!("invalid binary frame: {err}"),
                        }));
                    }
                    Ok((
                        ClientMsg::JoinRoom {
                            room_id,
                            player_name,
                            role,
                            reconnect_token,
                        },
                        _,
                    )) => {
                        let room_id = room_id.trim().to_string();
                        if room_id.is_empty() {
                            let _ = out_tx.try_send(OutboundFrame::from_msg(&ServerMsg::Error {
                                code: 400,
                                message: "room_id must not be empty".to_string(),
                            }));
                            continue;
                        }

                        if let Some((_, old_tx)) = joined_room.take() {
                            send_disconnect(&old_tx, client_id).await;
                        }

                        let fallback_token = state.next_reconnect_token(&room_id);
                        let mut attempts = 0u8;
                        let pending_name = player_name;
                        loop {
                            attempts += 1;
                            let room_tx = match state.get_or_create_room(&room_id) {
                                Ok(tx) => tx,
                                Err(reason) => {
                                    let _ = out_tx.try_send(OutboundFrame::from_msg(
                                        &ServerMsg::Error {
                                            code: 503,
                                            message: reason.to_string(),
                                        },
                                    ));
                                    break;
                                }
                            };

                            let cmd = RoomCommand::Join {
                                client_id,
                                player_name: pending_name.clone(),
                                role,
                                reconnect_token,
                                fallback_token,
                                tx: out_tx.clone(),
                            };
                            match room_tx.try_send(cmd) {
                                Ok(()) => {
                                    joined_room = Some((room_id, room_tx));
                                    break;
                                }
                                Err(mpsc::error::TrySendError::Full(_)) => {
                                    let _ = out_tx.try_send(OutboundFrame::from_msg(
                                        &ServerMsg::Error {
                                            code: 503,
                                            message: "room busy, retry shortly".to_string(),
                                        },
                                    ));
                                    break;
                                }
                                Err(mpsc::error::TrySendError::Closed(_)) => {
                                    state.remove_closed_room(&room_id);
                                    if attempts >= 2 {
                                        let _ = out_tx.try_send(OutboundFrame::from_msg(
                                            &ServerMsg::Error {
                                                code: 503,
                                                message: "room unavailable".to_string(),
                                            },
                                        ));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    Ok((ClientMsg::Ping { client_time_ms }, _)) => {
                        if let Some((_, room_tx)) = &joined_room {
                            match room_tx.try_send(RoomCommand::ClientMessage {
                                client_id,
                                msg: ClientMsg::Ping { client_time_ms },
                                mouse_aim: None,
                            }) {
                                Ok(()) => {}
                                Err(mpsc::error::TrySendError::Full(_)) => {
                                    let _ = out_tx.try_send(OutboundFrame::from_msg(
                                        &ServerMsg::Pong {
                                            client_time_ms,
                                            server_tick: 0,
                                        },
                                    ));
                                }
                                Err(mpsc::error::TrySendError::Closed(_)) => {
                                    joined_room = None;
                                    let _ = out_tx.try_send(OutboundFrame::from_msg(
                                        &ServerMsg::Pong {
                                            client_time_ms,
                                            server_tick: 0,
                                        },
                                    ));
                                }
                            }
                        } else {
                            let _ = out_tx.try_send(OutboundFrame::from_msg(&ServerMsg::Pong {
                                client_time_ms,
                                server_tick: 0,
                            }));
                        }
                    }
                    Ok((msg, mouse_aim)) => {
                        let is_input = matches!(msg, ClientMsg::InputTick { .. });
                        if let Some((_, room_tx)) = &joined_room {
                            match room_tx.try_send(RoomCommand::ClientMessage {
                                client_id,
                                msg,
                                mouse_aim,
                            }) {
                                Ok(()) => {}
                                Err(mpsc::error::TrySendError::Full(_)) => {
                                    if !is_input {
                                        let _ = out_tx.try_send(OutboundFrame::from_msg(
                                            &ServerMsg::Error {
                                                code: 429,
                                                message: "room command queue full".to_string(),
                                            },
                                        ));
                                    }
                                }
                                Err(mpsc::error::TrySendError::Closed(_)) => {
                                    joined_room = None;
                                    let _ = out_tx.try_send(OutboundFrame::from_msg(
                                        &ServerMsg::Error {
                                            code: 410,
                                            message: "room closed".to_string(),
                                        },
                                    ));
                                }
                            }
                        } else {
                            let _ = out_tx.try_send(OutboundFrame::from_msg(&ServerMsg::Error {
                                code: 400,
                                message: "must JoinRoom first".to_string(),
                            }));
                        }
                    }
                }
            }
            Ok(Message::Text(_)) => {
                match rate_limiter.check() {
                    RateLimitAction::Disconnect => break,
                    RateLimitAction::ThrottleSilent => continue,
                    RateLimitAction::ThrottleWarn | RateLimitAction::Allow => {}
                }
                let _ = out_tx.try_send(OutboundFrame::from_msg(&ServerMsg::Error {
                    code: 400,
                    message: "binary frames required".to_string(),
                }));
            }
            Ok(Message::Ping(data)) => {
                match rate_limiter.check() {
                    RateLimitAction::Disconnect => break,
                    RateLimitAction::ThrottleSilent => continue,
                    RateLimitAction::ThrottleWarn | RateLimitAction::Allow => {}
                }
                let _ = out_tx.try_send(OutboundFrame::Pong(data));
            }
            Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => {}
            Ok(Message::Close(_)) | Err(_) => break,
        }
    }

    if let Some((_, room_tx)) = joined_room.take() {
        send_disconnect(&room_tx, client_id).await;
    }
    drop(out_tx);
    let _ = writer.await;
}
