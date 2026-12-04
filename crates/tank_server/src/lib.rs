//! Lightweight multi-room WebSocket + HTTP/1.1 REST API server for deterministic
//! TankTrouble Arena matches, ladder snapshots, and `.ttrep` replay hosting.

#![forbid(unsafe_code)]

pub mod http_api;
pub mod room;

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use tank_core::config::TICK_HZ;
use tank_net::{ClientMsg, SeatRole, ServerMsg, DEFAULT_SERVER_PORT};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use crate::http_api::{handle_http_connection, peek_is_websocket, ReplayHub};
use crate::room::{spawn_room, ClientSender, RoomCommand, RoomHandle};

/// Bounded per-client outbound message queue depth so a slow client never stalls a room.
const CLIENT_OUTBOUND_QUEUE: usize = 256;

/// Runtime configuration for the TankTrouble WebSocket + HTTP API server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub bind_addr: String,
    pub max_rooms: usize,
    pub tick_hz: u32,
    pub verbose: bool,
    /// Optional directory for `ladder.json` and `replays/*.ttrep`. `None` uses in-memory storage.
    pub data_dir: Option<PathBuf>,
    /// Enable automatic `.ttrep` replay recording when room rounds complete or matches end.
    pub record_replays: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: format!("0.0.0.0:{DEFAULT_SERVER_PORT}"),
            max_rooms: 64,
            tick_hz: TICK_HZ,
            verbose: true,
            data_dir: None,
            record_replays: false,
        }
    }
}

/// Handle to a running background server (ideal for integration tests).
pub struct RunningServer {
    local_addr: SocketAddr,
    hub: Arc<ReplayHub>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<JoinHandle<()>>,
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

    pub fn hub(&self) -> Arc<ReplayHub> {
        Arc::clone(&self.hub)
    }

    /// Gracefully stop accepting new connections and wait for the accept loop to exit.
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.await;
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

struct RegistryState {
    rooms: HashMap<String, RoomHandle>,
    next_client_id: u32,
    next_generation: u64,
}

struct RoomRegistry {
    config: ServerConfig,
    state: Mutex<RegistryState>,
    hub: Arc<ReplayHub>,
}

impl RoomRegistry {
    fn new(config: ServerConfig, hub: Arc<ReplayHub>) -> Arc<Self> {
        Arc::new(Self {
            config,
            state: Mutex::new(RegistryState {
                rooms: HashMap::new(),
                next_client_id: 1,
                next_generation: 1,
            }),
            hub,
        })
    }

    fn active_room_count(&self) -> usize {
        let mut guard = self.state.lock().expect("registry mutex poisoned");
        guard.rooms.retain(|_, handle| !handle.is_closed());
        guard.rooms.len()
    }

    fn alloc_client_id(&self) -> u32 {
        let mut guard = self.state.lock().expect("registry mutex poisoned");
        let id = guard.next_client_id;
        guard.next_client_id = guard.next_client_id.wrapping_add(1).max(1);
        id
    }

    fn remove_room_if_generation(&self, room_id: &str, generation: u64) {
        let mut guard = self.state.lock().expect("registry mutex poisoned");
        if guard
            .rooms
            .get(room_id)
            .is_some_and(|h| h.generation == generation)
        {
            guard.rooms.remove(room_id);
        }
    }

    fn get_or_create_room(self: &Arc<Self>, room_id: &str) -> Result<RoomHandle, String> {
        let mut guard = self.state.lock().expect("registry mutex poisoned");
        // Prune any already-closed room actors before checking capacity.
        guard.rooms.retain(|_, handle| !handle.is_closed());

        if let Some(existing) = guard.rooms.get(room_id) {
            return Ok(existing.clone());
        }

        if guard.rooms.len() >= self.config.max_rooms {
            return Err(format!(
                "server room capacity reached (max_rooms={})",
                self.config.max_rooms
            ));
        }

        let generation = guard.next_generation;
        guard.next_generation = guard.next_generation.wrapping_add(1);

        let weak_reg = Arc::downgrade(self);
        let cleanup = Box::new(move |id: &str, gen: u64| {
            if let Some(reg) = weak_reg.upgrade() {
                reg.remove_room_if_generation(id, gen);
            }
        });

        let handle = spawn_room(
            room_id.to_string(),
            generation,
            self.config.tick_hz,
            self.config.verbose,
            self.config.record_replays,
            Some(Arc::clone(&self.hub)),
            cleanup,
        );
        guard.rooms.insert(room_id.to_string(), handle.clone());
        Ok(handle)
    }
}

/// Bind and start the dual HTTP/1.1 + WebSocket server in a background Tokio task.
pub async fn start_server(config: ServerConfig) -> io::Result<RunningServer> {
    let listener = TcpListener::bind(&config.bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let hub = Arc::new(ReplayHub::new(config.data_dir.clone()));
    let registry = RoomRegistry::new(config.clone(), Arc::clone(&hub));

    if config.verbose {
        let data_label = config
            .data_dir
            .as_ref()
            .map_or_else(|| "<in-memory>".to_string(), |p| p.display().to_string());
        eprintln!(
            "[tank_server] listening on http://{0} & ws://{0} (max_rooms={1}, tick_hz={2}Hz, data_dir={3}, record_replays={4})",
            local_addr, config.max_rooms, config.tick_hz, data_label, config.record_replays
        );
    }

    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
    let join_handle = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => {
                    if registry.config.verbose {
                        eprintln!("[tank_server] shutting down accept loop");
                    }
                    break;
                }
                accept_res = listener.accept() => {
                    match accept_res {
                        Ok((stream, peer_addr)) => {
                            let _ = stream.set_nodelay(true);
                            let reg = Arc::clone(&registry);
                            tokio::spawn(async move {
                                handle_connection(stream, peer_addr, reg).await;
                            });
                        }
                        Err(err) => {
                            if registry.config.verbose {
                                eprintln!("[tank_server] accept error: {err}");
                            }
                        }
                    }
                }
            }
        }
    });

    Ok(RunningServer {
        local_addr,
        hub,
        shutdown_tx: Some(shutdown_tx),
        join_handle: Some(join_handle),
    })
}

/// Run the WebSocket + HTTP API server in the foreground until the task is cancelled.
pub async fn run_server(config: ServerConfig) -> io::Result<()> {
    let mut server = start_server(config).await?;
    if let Some(handle) = server.join_handle.take() {
        let _ = handle.await;
    }
    Ok(())
}

async fn handle_connection(
    stream: TcpStream,
    peer_addr: SocketAddr,
    registry: Arc<RoomRegistry>,
) {
    match peek_is_websocket(&stream).await {
        Ok(None) => return,
        Ok(Some(true)) => handle_ws_connection(stream, peer_addr, registry).await,
        Ok(Some(false)) => {
            let reg_for_count = Arc::clone(&registry);
            let hub = Arc::clone(&registry.hub);
            let verbose = registry.config.verbose;
            handle_http_connection(
                stream,
                peer_addr,
                hub,
                move || reg_for_count.active_room_count(),
                verbose,
            )
            .await;
        }
        Err(err) => {
            if registry.config.verbose {
                eprintln!("[tank_server] peek failed from {peer_addr}: {err}");
            }
        }
    }
}

async fn handle_ws_connection(
    stream: TcpStream,
    peer_addr: SocketAddr,
    registry: Arc<RoomRegistry>,
) {
    let ws_stream = match tokio_tungstenite::accept_async(stream).await {
        Ok(ws) => ws,
        Err(err) => {
            if registry.config.verbose {
                eprintln!("[tank_server] handshake failed from {peer_addr}: {err}");
            }
            return;
        }
    };

    let client_id = registry.alloc_client_id();
    let (mut ws_tx, mut ws_rx) = ws_stream.split();
    let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(CLIENT_OUTBOUND_QUEUE);
    let sender = ClientSender::new(out_tx);

    let writer_task = tokio::spawn(async move {
        while let Some(frame) = out_rx.recv().await {
            if ws_tx.send(Message::Binary(frame)).await.is_err() {
                break;
            }
        }
        let _ = ws_tx.close().await;
    });

    let mut current_room: Option<RoomHandle> = None;

    while let Some(next_item) = ws_rx.next().await {
        let msg = match next_item {
            Ok(m) => m,
            Err(err) => {
                if registry.config.verbose {
                    eprintln!("[tank_server] client #{client_id} ({peer_addr}) ws error: {err}");
                }
                break;
            }
        };

        match msg {
            Message::Binary(bytes) => match ClientMsg::decode(&bytes) {
                Ok(client_msg) => {
                    dispatch_client_msg(
                        client_id,
                        client_msg,
                        &sender,
                        &registry,
                        &mut current_room,
                    );
                }
                Err(err) => {
                    if registry.config.verbose {
                        eprintln!(
                            "[tank_server] client #{client_id} ({peer_addr}) invalid binary frame: {err}"
                        );
                    }
                    sender.send_msg(&ServerMsg::Error {
                        code: 400,
                        message: format!("invalid binary frame: {err}"),
                    });
                }
            },
            Message::Text(_) => {
                if registry.config.verbose {
                    eprintln!(
                        "[tank_server] client #{client_id} ({peer_addr}) sent unexpected text frame"
                    );
                }
                sender.send_msg(&ServerMsg::Error {
                    code: 400,
                    message: "expected binary protocol frame".into(),
                });
            }
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }

    if let Some(room) = current_room.take() {
        let _ = room.send(RoomCommand::Disconnect { client_id });
    }

    drop(sender);
    let _ = writer_task.await;
}

fn dispatch_client_msg(
    client_id: u32,
    msg: ClientMsg,
    sender: &ClientSender,
    registry: &Arc<RoomRegistry>,
    current_room: &mut Option<RoomHandle>,
) {
    match msg {
        ClientMsg::JoinRoom {
            room_id,
            player_name,
            role,
            preferred_team,
        } => {
            let trimmed_room = room_id.trim();
            if trimmed_room.is_empty() {
                sender.send_msg(&ServerMsg::Error {
                    code: 400,
                    message: "room_id must not be empty".into(),
                });
                return;
            }
            if role == SeatRole::ServerLaika {
                sender.send_msg(&ServerMsg::Error {
                    code: 400,
                    message: "cannot join room directly as ServerLaika".into(),
                });
                return;
            }

            if let Some(prev) = current_room.take() {
                let _ = prev.send(RoomCommand::Disconnect { client_id });
            }

            // Retry once in case a room closed concurrently between lookup and send.
            let mut join_cmd = RoomCommand::Join {
                client_id,
                player_name,
                role,
                preferred_team,
                sender: sender.clone(),
            };
            for attempt in 0..2 {
                match registry.get_or_create_room(trimmed_room) {
                    Ok(handle) => match handle.send(join_cmd) {
                        Ok(()) => {
                            *current_room = Some(handle);
                            return;
                        }
                        Err(returned_cmd) => {
                            join_cmd = returned_cmd;
                            if attempt == 1 {
                                sender.send_msg(&ServerMsg::Error {
                                    code: 503,
                                    message: "room temporarily unavailable, please retry".into(),
                                });
                            }
                        }
                    },
                    Err(err) => {
                        sender.send_msg(&ServerMsg::Error {
                            code: 429,
                            message: err,
                        });
                        return;
                    }
                }
            }
        }
        ClientMsg::Ping { client_time_ms } => {
            if let Some(room) = current_room.as_ref() {
                if room
                    .send(RoomCommand::Ping {
                        client_id,
                        client_time_ms,
                    })
                    .is_err()
                {
                    *current_room = None;
                    sender.send_msg(&ServerMsg::Pong {
                        client_time_ms,
                        server_tick: 0,
                    });
                }
            } else {
                sender.send_msg(&ServerMsg::Pong {
                    client_time_ms,
                    server_tick: 0,
                });
            }
        }
        ClientMsg::ConfigureSeat { team, ready } => {
            forward_to_room(
                current_room,
                sender,
                RoomCommand::ConfigureSeat {
                    client_id,
                    team,
                    ready,
                },
            );
        }
        ClientMsg::HostCommand(action) => {
            forward_to_room(
                current_room,
                sender,
                RoomCommand::HostCommand { client_id, action },
            );
        }
        ClientMsg::InputTick {
            tick,
            input_byte,
            ping,
            client_checksum,
        } => {
            forward_to_room(
                current_room,
                sender,
                RoomCommand::InputTick {
                    client_id,
                    tick,
                    input_byte,
                    ping,
                    client_checksum,
                },
            );
        }
        ClientMsg::RequestSnapshot { from_tick } => {
            forward_to_room(
                current_room,
                sender,
                RoomCommand::RequestSnapshot {
                    client_id,
                    from_tick,
                },
            );
        }
    }
}

fn forward_to_room(
    current_room: &mut Option<RoomHandle>,
    sender: &ClientSender,
    cmd: RoomCommand,
) {
    let Some(room) = current_room.as_ref() else {
        sender.send_msg(&ServerMsg::Error {
            code: 400,
            message: "must join a room first".into(),
        });
        return;
    };
    if room.send(cmd).is_err() {
        *current_room = None;
        sender.send_msg(&ServerMsg::Error {
            code: 410,
            message: "room closed".into(),
        });
    }
}
