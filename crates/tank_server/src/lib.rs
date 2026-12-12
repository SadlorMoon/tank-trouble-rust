//! Pure-4399 authoritative 25Hz WebSocket + unified HTTP static/API server for TankTrouble.

#![forbid(unsafe_code)]

mod bots;
mod http;
pub mod mods;
pub mod room;
mod telemetry;

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tank_net::{decode_client_display, ClientMsg, ServerMsg, DEFAULT_SERVER_PORT};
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
    pub auto_record_replays: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: format!("0.0.0.0:{DEFAULT_SERVER_PORT}"),
            max_rooms: 64,
            max_ws_clients: DEFAULT_MAX_WS_CLIENTS,
            tick_hz: 25,
            web_dir: None,
            auto_record_replays: false,
        }
    }
}

pub(crate) struct ServerState {
    pub(crate) config: ServerConfig,
    pub(crate) repo_root: PathBuf,
    pub(crate) telemetry: Arc<telemetry::TelemetryStore>,
    active_ws_clients: AtomicUsize,
    next_client_id: AtomicU32,
    rooms: Mutex<HashMap<String, mpsc::Sender<RoomCommand>>>,
}

impl ServerState {
    pub(crate) fn new(config: ServerConfig) -> Self {
        let repo_root = bots::resolve_repo_root(config.web_dir.as_deref());
        let telemetry = Arc::new(telemetry::TelemetryStore::new(&repo_root));
        Self {
            config,
            repo_root,
            telemetry,
            active_ws_clients: AtomicUsize::new(0),
            next_client_id: AtomicU32::new(1),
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

    fn next_reconnect_token() -> Option<u128> {
        let mut bytes=[0u8;16];
        getrandom::getrandom(&mut bytes).ok()?;
        let token=u128::from_le_bytes(bytes);
        // Never issue a value that could be confused with an old 64-bit credential.
        (token >> 64 != 0).then_some(token)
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
            self.config.auto_record_replays,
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
                let (stream, peer_addr) = match accepted {
                    Ok(pair) => pair,
                    Err(err) => {
                        eprintln!("accept error: {err}");
                        continue;
                    }
                };
                let peer_ip = peer_addr.ip();
                let conn_state = Arc::clone(&state);
                tokio::spawn(async move {
                    serve_connection(stream, peer_ip, conn_state).await;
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

async fn serve_connection(stream: TcpStream, peer_ip: IpAddr, state: Arc<ServerState>) {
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
        http::handle_http_connection(stream, state, peer_ip).await;
        return;
    }

    let Ok(local_addr) = stream.local_addr() else { return };
    let local_ws = http::is_loopback_ip(peer_ip) && local_addr.ip().is_loopback();
    struct WsClientGuard(Arc<ServerState>);
    impl Drop for WsClientGuard { fn drop(&mut self) { self.0.active_ws_clients.fetch_sub(1, Ordering::AcqRel); } }
    let mut ws_guard = None;
    let ws_config = WebSocketConfig {
        max_message_size: Some(WS_MAX_MESSAGE_SIZE),
        max_frame_size: Some(WS_MAX_FRAME_SIZE),
        ..WebSocketConfig::default()
    };
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response, ErrorResponse};
    let upgrade = tokio_tungstenite::accept_hdr_async_with_config(stream, |req: &Request, resp: Response| {
        let deny = |status| { let mut e = ErrorResponse::new(None); *e.status_mut() = status; e };
        use tokio_tungstenite::tungstenite::http::StatusCode;
        let mut hosts = req.headers().get_all("host").iter();
        let mut origins = req.headers().get_all("origin").iter();
        let origin=origins.next();
        // Browsers send Origin. Native clients (including port-forwarded SDK bridges) do not.
        if local_ws && origin.is_some() && !(hosts.next().and_then(|h|h.to_str().ok()).is_some_and(|h|http::loopback_authority(h,local_addr.port()))
            && hosts.next().is_none() && origin.and_then(|v|v.to_str().ok()).and_then(|v|v.strip_prefix("http://")).is_some_and(|h|http::loopback_authority(h,local_addr.port())) && origins.next().is_none()) {
            return Err(deny(StatusCode::FORBIDDEN));
        }
        if !state.try_acquire_ws_slot() { return Err(deny(StatusCode::SERVICE_UNAVAILABLE)); }
        ws_guard=Some(WsClientGuard(Arc::clone(&state)));
        Ok(resp)
    }, Some(ws_config));
    let Ok(Ok(ws_stream)) = tokio::time::timeout(Duration::from_secs(10),upgrade).await else { return };
    let _ws_guard=ws_guard;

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

    let join_deadline=tokio::time::Instant::now()+Duration::from_secs(15);
    loop {
        let next=if joined_room.is_some(){ws_read.next().await} else { tokio::time::timeout_at(join_deadline,ws_read.next()).await.ok().flatten() };
        let Some(next_msg)=next else { break };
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
                match decode_client_display(&payload) {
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
                        _,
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

                        let Some(fallback_token) = ServerState::next_reconnect_token() else { break };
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

                            let (ack_tx,ack_rx)=oneshot::channel();
                            let cmd = RoomCommand::Join {
                                ack: ack_tx,
                                client_id,
                                player_name: pending_name.clone(),
                                role,
                                reconnect_token,
                                fallback_token,
                                tx: out_tx.clone(),
                            };
                            match room_tx.try_send(cmd) {
                                Ok(()) => {
                                    if matches!(tokio::time::timeout(Duration::from_secs(10),ack_rx).await, Ok(Ok(true))) { joined_room=Some((room_id,room_tx)); } else { send_disconnect(&room_tx,client_id).await; }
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
                    Ok((ClientMsg::Ping { client_time_ms }, _, _, _)) => {
                        if let Some((_, room_tx)) = &joined_room {
                            match room_tx.try_send(RoomCommand::ClientMessage {
                                client_id,
                                msg: ClientMsg::Ping { client_time_ms },
                                mouse_aim: None,
                                say: None,
                                display: vec![],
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
                    Ok((msg, mouse_aim, say, display)) => {
                        let is_input = matches!(msg, ClientMsg::InputTick { .. });
                        if let Some((_, room_tx)) = &joined_room {
                            match room_tx.try_send(RoomCommand::ClientMessage {
                                client_id,
                                msg,
                                mouse_aim,
                                say,
                                display,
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
    writer.abort();
    let _ = writer.await;
}
