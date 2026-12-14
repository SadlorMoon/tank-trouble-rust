//! Online `SeatRole::BotBridge` client (`tank_arena connect`).
//!
//! Connects any unaltered JSON-Lines SDK Bot (or built-in `BotSpec`) to a live
//! `tank_server` room over plaintext WebSocket (`ws://`), runs a bit-exact local
//! `tank_core::Battle` simulation from server-forwarded inputs, verifies
//! `state_checksum`, enforces non-blocking slow-reply fallback (reusing the
//! previous frame's 5-key input on timeout), and bridges T4 team short messages.

use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tank_ai::{LaikaBot, WorldThreats};
use tank_core::{
    Battle, BattleSettings, Hit, Point, SimEvent, TankInput,
};
use tank_net::{
    decode_input_byte, decode_server_msg_ext, decode_state_snapshot_brawl_due,
    encode_client_input_ext, encode_input_byte, ClientMsg, LobbySeat, SeatRole, ServerMsg,
    DEFAULT_SERVER_PORT,
};
use tungstenite::{Message, WebSocket};

#[cfg(feature = "game-bots")]
use crate::builtin_bots::EmbeddedBotKind;
use crate::protocol::{
    build_tick_observation_with_team_msgs, build_visible_events, TeamMessageObs, TickObservation,
};
use crate::runner::BotSpec;
use crate::subprocess_bot::{SubprocessBot, SubprocessStepOutcome};

const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const WS_IDLE_READ_TIMEOUT: Duration = Duration::from_millis(500);
const WS_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const SNAPSHOT_PEEK_TIMEOUT: Duration = Duration::from_millis(5);
const CHECKSUM_REPORT_INTERVAL: u64 = 25;

#[derive(Clone, Debug)]
pub struct ConnectConfig {
    pub server: String,
    pub room: String,
    pub bot: BotSpec,
    pub name: Option<String>,
    pub timeout_ms: u64,
    pub auto_ready: bool,
    pub max_rounds: Option<usize>,
    /// Picture to show on this bot's seat card (`--portrait`), already read and checked.
    pub portrait: Option<Vec<u8>>,
}

/// Reads a seat-card picture for `connect --portrait` and checks it the way the room
/// server will, so a bad file stops before joining instead of ending the match.
pub fn read_portrait_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read --portrait file: {e}"))?;
    if !tank_net::portrait_bytes_ok(&bytes) {
        return Err(format!(
            "--portrait must be a JPEG, PNG or WebP of at most {} KiB, or an animated TTAP of at most {} KiB, \
             whose picture is at most {} pixels a side and {} pixels in all",
            tank_net::MAX_STILL_PORTRAIT_BYTES / 1024,
            tank_net::MAX_PORTRAIT_BYTES / 1024,
            tank_net::MAX_PORTRAIT_SIDE,
            tank_net::MAX_PORTRAIT_PIXELS
        ));
    }
    Ok(bytes)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectReport {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_budget: Option<crate::ThinkingBudget>,
    pub ws_url: String,
    pub room: String,
    pub slot: u8,
    pub rounds_completed: usize,
    pub ticks_simulated: u64,
    pub bot_timeouts: u64,
    pub scores: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WsEndpoint {
    ws_url: String,
    host: String,
    port: u16,
}

fn parse_port(raw_port: &str, full_input: &str) -> Result<u16, String> {
    let port: u16 = raw_port
        .parse()
        .map_err(|_| format!("invalid port `{raw_port}` in `{full_input}`"))?;
    if port == 0 {
        return Err(format!("port must be > 0 in `{full_input}`"));
    }
    Ok(port)
}

fn parse_ws_endpoint(raw: &str) -> Result<WsEndpoint, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("server address must not be empty".to_string());
    }
    if trimmed.chars().any(|c| c.is_ascii_whitespace()) {
        return Err(format!(
            "server address must not contain whitespace: `{trimmed}`"
        ));
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("wss://") || lower.starts_with("https://") {
        return Err(format!(
            "TLS (`wss://` / `https://`) is not supported; please use plaintext `ws://` (当前仅支持 ws:// 明文连接): `{trimmed}`"
        ));
    }

    let (had_scheme, rest) = if lower.starts_with("ws://") {
        (true, &trimmed[5..])
    } else if lower.starts_with("http://") {
        (true, &trimmed[7..])
    } else if trimmed.contains("://") {
        return Err(format!(
            "unsupported URL scheme in `{trimmed}` (expected `ws://`, `http://`, or `host:port`)"
        ));
    } else {
        (false, trimmed)
    };

    let split_idx = match (rest.find('/'), rest.find('?')) {
        (Some(s), Some(q)) => Some(s.min(q)),
        (Some(s), None) => Some(s),
        (None, Some(q)) => Some(q),
        (None, None) => None,
    };
    let (authority, tail) = match split_idx {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };

    if authority.is_empty() {
        return Err(format!("missing host in server address `{trimmed}`"));
    }

    let (host, authority_out, port) = if authority.starts_with('[') {
        let Some(close_idx) = authority.find(']') else {
            return Err(format!("unclosed IPv6 bracket in `{trimmed}`"));
        };
        let inner = &authority[1..close_idx];
        if inner.is_empty() {
            return Err(format!("empty IPv6 host in `{trimmed}`"));
        }
        let after = &authority[close_idx + 1..];
        if after.is_empty() {
            if had_scheme {
                (inner.to_string(), format!("[{inner}]"), 80)
            } else {
                (
                    inner.to_string(),
                    format!("[{inner}]:{DEFAULT_SERVER_PORT}"),
                    DEFAULT_SERVER_PORT,
                )
            }
        } else if let Some(port_str) = after.strip_prefix(':') {
            let p = parse_port(port_str, trimmed)?;
            (inner.to_string(), format!("[{inner}]:{p}"), p)
        } else {
            return Err(format!("invalid authority `{authority}` in `{trimmed}`"));
        }
    } else {
        if authority.matches(':').count() > 1 {
            return Err(format!(
                "IPv6 host must be bracketed (e.g. `[::1]:18080`) in `{trimmed}`"
            ));
        }
        if let Some((h, port_str)) = authority.split_once(':') {
            if h.is_empty() {
                return Err(format!("missing host before `:` in `{trimmed}`"));
            }
            let p = parse_port(port_str, trimmed)?;
            (h.to_string(), format!("{h}:{p}"), p)
        } else if had_scheme {
            (authority.to_string(), authority.to_string(), 80)
        } else {
            (
                authority.to_string(),
                format!("{authority}:{DEFAULT_SERVER_PORT}"),
                DEFAULT_SERVER_PORT,
            )
        }
    };

    let norm_path = if tail.is_empty() || tail == "/" {
        "/ws".to_string()
    } else if let Some(query) = tail.strip_prefix("/?") {
        format!("/ws?{query}")
    } else if tail.starts_with('?') {
        format!("/ws{tail}")
    } else {
        tail.to_string()
    };

    Ok(WsEndpoint {
        ws_url: format!("ws://{authority_out}{norm_path}"),
        host,
        port,
    })
}

/// Normalizes a user-provided server address into a canonical `ws://host:port/path` URL.
///
/// Supports `"ws://host:port/ws"`, `"ws://host:port"`, `"http://host:port/..."`, and bare
/// `"127.0.0.1:18080"` / `"localhost:18080"`, automatically defaulting empty/`"/"` paths to `"/ws"`.
/// Rejects `"wss://"` and `"https://"` with a clear plaintext-only message.
pub fn normalize_ws_url(raw: &str) -> Result<String, String> {
    Ok(parse_ws_endpoint(raw)?.ws_url)
}

fn connect_ws(endpoint: &WsEndpoint) -> Result<WebSocket<TcpStream>, String> {
    let addrs: Vec<_> = (endpoint.host.as_str(), endpoint.port)
        .to_socket_addrs()
        .map_err(|e| {
            format!(
                "failed to resolve `{}:{}`: {e}",
                endpoint.host, endpoint.port
            )
        })?
        .collect();
    if addrs.is_empty() {
        return Err(format!(
            "no socket addresses resolved for `{}:{}`",
            endpoint.host, endpoint.port
        ));
    }

    let mut last_err: Option<io::Error> = None;
    let mut connected: Option<TcpStream> = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, TCP_CONNECT_TIMEOUT) {
            Ok(stream) => {
                connected = Some(stream);
                break;
            }
            Err(err) => last_err = Some(err),
        }
    }

    let tcp_stream = match connected {
        Some(s) => s,
        None => {
            let detail = last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "connection failed".to_string());
            return Err(format!(
                "failed to connect TCP to `{}:{}`: {detail}",
                endpoint.host, endpoint.port
            ));
        }
    };

    let _ = tcp_stream.set_nodelay(true);
    let _ = tcp_stream.set_read_timeout(Some(TCP_CONNECT_TIMEOUT));
    let _ = tcp_stream.set_write_timeout(Some(WS_WRITE_TIMEOUT));

    let (ws, _resp) = tungstenite::client(endpoint.ws_url.as_str(), tcp_stream)
        .map_err(|e| format!("WebSocket handshake failed for `{}`: {e}", endpoint.ws_url))?;
    Ok(ws)
}

enum WsReadError {
    Closed,
    Fatal(String),
}

struct WsConnection {
    ws: WebSocket<TcpStream>,
    pending: Option<Message>,
    read_timeout: Option<Duration>,
}

impl WsConnection {
    fn new(ws: WebSocket<TcpStream>) -> Self {
        Self {
            ws,
            pending: None,
            read_timeout: Some(TCP_CONNECT_TIMEOUT),
        }
    }

    fn set_read_timeout(&mut self, timeout: Option<Duration>) {
        if self.read_timeout != timeout {
            let _ = self.ws.get_ref().set_read_timeout(timeout);
            self.read_timeout = timeout;
        }
    }

    fn send_binary(&mut self, payload: Vec<u8>) -> Result<(), String> {
        self.ws
            .send(Message::Binary(payload))
            .map_err(|e| format!("WebSocket send failed: {e}"))
    }

    fn send_pong(&mut self, payload: Vec<u8>) -> Result<(), String> {
        self.ws
            .send(Message::Pong(payload))
            .map_err(|e| format!("WebSocket pong failed: {e}"))
    }

    fn next_message(&mut self, timeout: Option<Duration>) -> Result<Option<Message>, WsReadError> {
        if let Some(msg) = self.pending.take() {
            return Ok(Some(msg));
        }
        self.set_read_timeout(timeout);
        match self.ws.read() {
            Ok(msg) => Ok(Some(msg)),
            Err(tungstenite::Error::Io(ref io_err))
                if matches!(
                    io_err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                Err(WsReadError::Closed)
            }
            Err(other) => Err(WsReadError::Fatal(format!("WebSocket read error: {other}"))),
        }
    }

    fn put_back(&mut self, msg: Message) {
        self.pending = Some(msg);
    }

    fn close_cleanly(&mut self) {
        self.set_read_timeout(Some(Duration::from_millis(40)));
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }
}

enum WorkerCmd {
    Step {
        req_id: u64,
        start: std::time::Instant,
        round: u64,
        obs: Box<TickObservation>,
    },
    End {
        scores: Vec<u64>,
    },
    Shutdown,
}

struct WorkerReply {
    req_id: u64,
    round: u64,
    outcome: SubprocessStepOutcome,
}

struct AsyncSubprocessWorker {
    latest_thought: Option<String>,
    profile: Option<tank_core::BotProfile>,
    cmd_tx: Sender<WorkerCmd>,
    reply_rx: Receiver<WorkerReply>,
    in_flight: Option<u64>,
    next_req_id: u64,
    ended: bool,
    join_handle: Option<JoinHandle<()>>,
}

impl AsyncSubprocessWorker {
    fn spawn(bot: SubprocessBot) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let (reply_tx, reply_rx) = mpsc::channel::<WorkerReply>();
        let handle = thread::spawn(move || {
            let mut bot = bot;
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    WorkerCmd::Step { req_id, start, round, obs } => {
                        let outcome = bot.step_outcome_since(&obs, start);
                        if reply_tx
                            .send(WorkerReply {
                                req_id,
                                round,
                                outcome,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    WorkerCmd::End { scores } => {
                        bot.send_end(&scores);
                        bot.shutdown();
                        break;
                    }
                    WorkerCmd::Shutdown => {
                        bot.shutdown();
                        break;
                    }
                }
            }
            bot.shutdown();
        });

        Self {
            cmd_tx,
            reply_rx,
            in_flight: None,
            latest_thought: None,
            profile: None,
            next_req_id: 1,
            ended: false,
            join_handle: Some(handle),
        }
    }

    fn discard_late_replies(&mut self) {
        while let Ok(reply) = self.reply_rx.try_recv() {
            if Some(reply.req_id) == self.in_flight { self.in_flight = None; }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn query_tick(
        &mut self,
        battle: &Battle,
        my_id: usize,
        current_round: u64,
        max_bullets: usize,
        pending_team_msgs: &mut Vec<TeamMessageObs>,
        fallback_raw_events: &[SimEvent],
        tick_timeout: Duration,
        last_input_byte: &mut u8,
        bot_timeouts: &mut u64,
    ) -> Option<String> {
        self.latest_thought = None;
        self.discard_late_replies();

        if self.in_flight.is_some() {
            pending_team_msgs.clear();
            *bot_timeouts = bot_timeouts.saturating_add(1);
            return None;
        }

        let full_snapshot = battle.snapshot();
        let mut obs = build_tick_observation_with_team_msgs(
            battle,
            &full_snapshot,
            my_id,
            Some(current_round),
            max_bullets,
            std::mem::take(pending_team_msgs),
        );
        if obs.events.is_empty() && !fallback_raw_events.is_empty() {
            let visible = full_snapshot.visible_for(Some(my_id));
            obs.events = build_visible_events(fallback_raw_events, &visible);
        }

        let req_id = self.next_req_id;
        self.next_req_id = self.next_req_id.saturating_add(1);
        if self
            .cmd_tx
            .send(WorkerCmd::Step {
                req_id,
                start: std::time::Instant::now(),
                round: current_round,
                obs: Box::new(obs),
            })
            .is_err()
        {
            *bot_timeouts = bot_timeouts.saturating_add(1);
            return None;
        }
        self.in_flight = Some(req_id);

        // The reader timestamp decides eligibility. Leave bounded scheduling
        // room to deliver an on-time parsed result without extending the bot deadline.
        match self.reply_rx.recv_timeout(tick_timeout.saturating_add(Duration::from_millis(2))) {
            Ok(reply) => {
                if Some(reply.req_id) == self.in_flight {
                    self.in_flight = None;
                }
                if reply.round == current_round && !reply.outcome.timed_out {
                    *last_input_byte = encode_input_byte(reply.outcome.input);
                    self.latest_thought = reply.outcome.thought;
                    reply.outcome.say
                } else {
                    *bot_timeouts = bot_timeouts.saturating_add(1);
                    None
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                *bot_timeouts = bot_timeouts.saturating_add(1);
                None
            }
            Err(RecvTimeoutError::Disconnected) => {
                self.in_flight = None;
                *bot_timeouts = bot_timeouts.saturating_add(1);
                None
            }
        }
    }

    fn send_end(&mut self, scores: &[u64]) {
        if self.ended {
            return;
        }
        self.ended = true;
        let _ = self.cmd_tx.send(WorkerCmd::End {
            scores: scores.to_vec(),
        });
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for AsyncSubprocessWorker {
    fn drop(&mut self) {
        if !self.ended {
            self.ended = true;
            let _ = self.cmd_tx.send(WorkerCmd::Shutdown);
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

// One driver per seat; boxing the Laika state would only add an indirection.
#[allow(clippy::large_enum_variant)]
enum BotDriver {
    Dummy,
    Laika {
        bot: Option<LaikaBot>,
        settings: BattleSettings,
        base_seed: u64,
    },
    Subprocess(AsyncSubprocessWorker),
}

impl BotDriver {
    fn new(spec: &BotSpec, timeout_ms: u64) -> Result<Self, String> {
        let pipe_timeout = Duration::from_millis(timeout_ms.max(1));
        match spec {
            BotSpec::Dummy => Ok(Self::Dummy),
            BotSpec::Laika => Ok(Self::Laika {
                bot: None,
                settings: BattleSettings::default(),
                base_seed: 4399,
            }),
            #[cfg(feature = "game-bots")]
            BotSpec::Master => Ok(Self::Subprocess(AsyncSubprocessWorker::spawn(
                SubprocessBot::spawn_embedded(EmbeddedBotKind::Master, pipe_timeout)?,
            ))),
            #[cfg(feature = "game-bots")]
            BotSpec::Sniper => Ok(Self::Subprocess(AsyncSubprocessWorker::spawn(
                SubprocessBot::spawn_embedded(EmbeddedBotKind::Sniper, pipe_timeout)?,
            ))),
            #[cfg(feature = "game-bots")]
            BotSpec::Rusher => Ok(Self::Subprocess(AsyncSubprocessWorker::spawn(
                SubprocessBot::spawn_embedded(EmbeddedBotKind::Rusher, pipe_timeout)?,
            ))),
            #[cfg(feature = "game-bots")]
            BotSpec::Trapper => Ok(Self::Subprocess(AsyncSubprocessWorker::spawn(
                SubprocessBot::spawn_embedded(EmbeddedBotKind::Trapper, pipe_timeout)?,
            ))),
            BotSpec::Command(cmd) => {
                let mut worker = AsyncSubprocessWorker::spawn(SubprocessBot::spawn(cmd, pipe_timeout)?);
                worker.profile = crate::profile::profile_for(spec, None);
                Ok(Self::Subprocess(worker))
            }
        }
    }

    fn on_match_start(&mut self, slot: usize, settings: BattleSettings, seed: u64) {
        if let Self::Laika {
            bot,
            settings: s,
            base_seed,
        } = self
        {
            *s = settings;
            *base_seed = seed;
            *bot = Some(LaikaBot::new(slot, settings).with_round_start_seed(seed));
        }
    }

    fn on_round_reset(&mut self, slot: usize, round_number: u64) {
        if let Self::Laika {
            bot,
            settings,
            base_seed,
        } = self
        {
            let round_seed = base_seed.wrapping_add(round_number.saturating_sub(1));
            *bot = Some(LaikaBot::new(slot, *settings).with_round_start_seed(round_seed));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn query_for_tick(
        &mut self,
        battle: &Battle,
        my_id: usize,
        max_bullets: usize,
        pending_team_msgs: &mut Vec<TeamMessageObs>,
        fallback_raw_events: &[SimEvent],
        tick_timeout: Duration,
        last_input_byte: &mut u8,
        bot_timeouts: &mut u64,
    ) -> Option<String> {
        let current_round = battle.round_number();
        match self {
            Self::Dummy => {
                pending_team_msgs.clear();
                *last_input_byte = 0;
                None
            }
            Self::Laika {
                bot,
                settings,
                base_seed,
            } => {
                pending_team_msgs.clear();
                let laika = bot.get_or_insert_with(|| {
                    LaikaBot::new(my_id, *settings).with_round_start_seed(*base_seed)
                });
                let full_snap = battle.snapshot();
                let vis = full_snap.visible_for(None);
                let is_alive = vis.tanks().get(my_id).is_some_and(|t| t.alive);
                let inp = if is_alive {
                    let threats = WorldThreats::from_snapshot(battle.maze(), &vis);
                    laika.decide_snapshot_with_threats(battle.maze(), &vis, &threats)
                } else {
                    TankInput::default()
                };
                *last_input_byte = encode_input_byte(inp);
                None
            }
            Self::Subprocess(worker) => worker.query_tick(
                battle,
                my_id,
                current_round,
                max_bullets,
                pending_team_msgs,
                fallback_raw_events,
                tick_timeout,
                last_input_byte,
                bot_timeouts,
            ),
        }
    }

    fn send_end(&mut self, scores: &[u64]) {
        if let Self::Subprocess(worker) = self {
            worker.send_end(scores);
        }
    }
}

/// Mirrors `tank_server/src/room.rs` lines 1418-1454 to assign custom teams from lobby seats.
fn resolve_lobby_custom_teams(seats: &[LobbySeat], tank_count: usize) -> Option<Vec<u8>> {
    if seats.len() < tank_count || tank_count < 2 {
        return None;
    }
    let active_seats = &seats[..tank_count];
    if !active_seats.iter().any(|s| s.team.is_some()) {
        return None;
    }
    let mut used = [false; 256];
    for seat in active_seats {
        if let Some(t) = seat.team {
            used[usize::from(t)] = true;
        }
    }
    let mut next_solo = 0u8;
    let mut teams_vec = Vec::with_capacity(tank_count);
    for seat in active_seats {
        if let Some(t) = seat.team {
            teams_vec.push(t);
        } else {
            while used[usize::from(next_solo)] && next_solo < 254 {
                next_solo += 1;
            }
            used[usize::from(next_solo)] = true;
            teams_vec.push(next_solo);
        }
    }
    let mut distinct = teams_vec.clone();
    distinct.sort_unstable();
    distinct.dedup();
    if (2..tank_count).contains(&distinct.len()) {
        Some(teams_vec)
    } else {
        None
    }
}

/// Peek up to `SNAPSHOT_PEEK_TIMEOUT` for an immediately-queued `ServerMsg::StateSnapshot`
/// matching `expected_tick` (sent by `tank_server` right after `MatchStart` or brawl crate spawn).
/// Any non-matching frame is preserved losslessly via `conn.put_back(...)`.
fn try_absorb_immediate_snapshot(
    conn: &mut WsConnection,
    battle: &mut Battle,
    expected_tick: u64,
    brawl_mode: bool,
    next_brawl_crate_tick: &mut Option<u64>,
) -> Result<bool, WsReadError> {
    loop {
        let Some(msg) = conn.next_message(Some(SNAPSHOT_PEEK_TIMEOUT))? else {
            return Ok(false);
        };
        match msg {
            Message::Ping(payload) => {
                conn.send_pong(payload).map_err(WsReadError::Fatal)?;
            }
            Message::Pong(_) | Message::Frame(_) => {}
            Message::Binary(raw) => match decode_server_msg_ext(&raw) {
                Ok((ServerMsg::StateSnapshot { tick, state_bytes }, _, _))
                    if tick == expected_tick =>
                {
                    let updated = Battle::from_state_bytes(&state_bytes)
                        .map_err(|e| WsReadError::Fatal(format!("invalid StateSnapshot: {e}")))?;
                    *battle = updated;
                    if brawl_mode {
                        if let Some(due) = decode_state_snapshot_brawl_due(&raw) {
                            *next_brawl_crate_tick = Some(due);
                        }
                    }
                    return Ok(true);
                }
                _ => {
                    conn.put_back(Message::Binary(raw));
                    return Ok(false);
                }
            },
            other => {
                conn.put_back(other);
                return Ok(false);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_bot_and_send_input(
    conn: &mut WsConnection,
    bot_driver: &mut BotDriver,
    battle: &Battle,
    my_slot: u8,
    max_bullets: usize,
    pending_team_msgs: &mut Vec<TeamMessageObs>,
    fallback_raw_events: &[SimEvent],
    tick_timeout: Duration,
    last_input_byte: &mut u8,
    bot_timeouts: &mut u64,
    last_queried_frame: &mut Option<(u64, u64)>,
    sent_frozen_zero: &mut bool,
) -> Result<(), String> {
    let state_tick = battle.tick();
    let client_checksum =
        (state_tick > 0 && state_tick.is_multiple_of(CHECKSUM_REPORT_INTERVAL)).then(|| battle.state_checksum());

    if battle.phase().frozen() {
        *last_input_byte = 0;
        if !*sent_frozen_zero || client_checksum.is_some() {
            let wire = encode_client_input_ext(state_tick, 0, client_checksum, None, None);
            conn.send_binary(wire)?;
            *sent_frozen_zero = true;
        }
        return Ok(());
    }

    *sent_frozen_zero = false;
    let say_to_send = bot_driver.query_for_tick(
        battle,
        usize::from(my_slot),
        max_bullets,
        pending_team_msgs,
        fallback_raw_events,
        tick_timeout,
        last_input_byte,
        bot_timeouts,
    );
    *last_queried_frame = Some((battle.round_number(), state_tick));

    let (thought, profile) = if let BotDriver::Subprocess(worker) = bot_driver {
        (worker.latest_thought.take(), worker.profile.take())
    } else { (None,None) };
    let wire = tank_net::encode_bot_input(
        state_tick,
        *last_input_byte,
        client_checksum,
        say_to_send.as_deref(), thought.as_deref(), profile.as_ref(),
    );
    conn.send_binary(wire)
}

/// Connects `config.bot` to an online `tank_server` room as `SeatRole::BotBridge` and plays
/// until `config.max_rounds` rounds complete or the server closes the connection.
pub fn run_connect(config: &ConnectConfig) -> Result<ConnectReport, String> {
    let room_id = config.room.trim().to_string();
    if room_id.is_empty() {
        return Err("room id must not be empty".to_string());
    }
    if config.max_rounds == Some(0) {
        return Err("max_rounds must be at least 1 when specified".to_string());
    }

    let endpoint = parse_ws_endpoint(&config.server)?;
    let ws_url = endpoint.ws_url.clone();
    let budget = crate::ThinkingBudget::new(config.timeout_ms);
    let tick_timeout = Duration::from_millis(budget.timeout_ms);

    // Validate & launch bot driver up front so broken commands fail before occupying a lobby seat.
    let mut bot_driver = BotDriver::new(&config.bot, config.timeout_ms)?;

    if matches!(bot_driver, BotDriver::Subprocess(_)) {
        thread::sleep(crate::BOT_STARTUP_WINDOW); // before joining a room, never hold its clock
    }
    let ws = connect_ws(&endpoint)?;
    let mut conn = WsConnection::new(ws);

    let player_name = config
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| config.bot.default_name(0));

    let join_bytes = ClientMsg::JoinRoom {
        room_id: room_id.clone(),
        player_name,
        role: SeatRole::BotBridge,
        reconnect_token: None,
    }
    .encode();
    conn.send_binary(join_bytes)?;

    let mut my_slot: Option<u8> = None;
    let mut lobby_seats: Vec<LobbySeat> = Vec::new();
    let mut battle: Option<Battle> = None;
    let mut max_bullets: usize = 5;
    let mut brawl_mode = false;
    let mut next_brawl_crate_tick: Option<u64> = None;

    let mut last_input_byte: u8 = 0;
    let mut pending_team_msgs: Vec<TeamMessageObs> = Vec::new();
    let mut last_queried_frame: Option<(u64, u64)> = None;
    let mut sent_frozen_zero = false;

    let mut rounds_completed: usize = 0;
    let mut ticks_simulated: u64 = 0;
    let mut bot_timeouts: u64 = 0;

    let mut inputs_buf: Vec<TankInput> = Vec::new();
    let mut hits_buf: Vec<Hit> = Vec::new();
    let mut saved_raw_events: Vec<SimEvent> = Vec::new();

    loop {
        let msg = match conn.next_message(Some(WS_IDLE_READ_TIMEOUT)) {
            Ok(Some(m)) => m,
            Ok(None) => continue,
            Err(WsReadError::Closed) => {
                if let Some(slot) = my_slot {
                    let scores = battle
                        .as_ref()
                        .map_or_else(Vec::new, |b| b.scores().to_vec());
                    if battle.is_some() {
                        bot_driver.send_end(&scores);
                    }
                    return Ok(ConnectReport {
                        thinking_budget: Some(budget),
                        ws_url,
                        room: room_id,
                        slot,
                        rounds_completed,
                        ticks_simulated,
                        bot_timeouts,
                        scores,
                    });
                }
                return Err("connection closed before taking a seat".to_string());
            }
            Err(WsReadError::Fatal(err)) => {
                if let Some(ref b) = battle {
                    bot_driver.send_end(b.scores());
                }
                return Err(err);
            }
        };

        match msg {
            Message::Ping(payload) => {
                conn.send_pong(payload)?;
            }
            Message::Pong(_) | Message::Frame(_) => {}
            Message::Close(_) => {
                conn.close_cleanly();
                if let Some(slot) = my_slot {
                    let scores = battle
                        .as_ref()
                        .map_or_else(Vec::new, |b| b.scores().to_vec());
                    if battle.is_some() {
                        bot_driver.send_end(&scores);
                    }
                    return Ok(ConnectReport {
                        thinking_budget: Some(budget),
                        ws_url,
                        room: room_id,
                        slot,
                        rounds_completed,
                        ticks_simulated,
                        bot_timeouts,
                        scores,
                    });
                }
                return Err("server closed connection before assigning a BotBridge seat".to_string());
            }
            Message::Text(text) => {
                return Err(format!("unexpected text frame from server: {text}"));
            }
            Message::Binary(raw) => {
                let (server_msg, mouse_aims, net_team_msgs) = decode_server_msg_ext(&raw)
                    .map_err(|e| format!("failed to decode server message: {e}"))?;

                match server_msg {
                    ServerMsg::Welcome {
                        your_slot, seats, ..
                    } => {
                        let Some(slot) = your_slot else {
                            conn.close_cleanly();
                            return Err(
                                "could not take a BotBridge seat (room is full or match already in progress)"
                                    .to_string(),
                            );
                        };
                        my_slot = Some(slot);
                        lobby_seats = seats;
                        if let Some(bytes) = &config.portrait {
                            conn.send_binary(ClientMsg::SetPortrait { bytes: bytes.clone() }.encode())?;
                        }
                        if config.auto_ready {
                            conn.send_binary(ClientMsg::SetReady { ready: true }.encode())?;
                        }
                    }
                    ServerMsg::LobbyUpdate { seats, .. } => {
                        lobby_seats = seats;
                    }
                    ServerMsg::Pong { .. } | ServerMsg::Portrait { .. } => {}
                    ServerMsg::Error { code, message } => {
                        if let Some(ref b) = battle {
                            bot_driver.send_end(b.scores());
                        }
                        conn.close_cleanly();
                        return Err(format!("server error {code}: {message}"));
                    }
                    ServerMsg::MatchStart(info) => {
                        if let Some(s) = info.your_slot {
                            my_slot = Some(s);
                        }
                        let Some(slot) = my_slot else {
                            conn.close_cleanly();
                            return Err(
                                "could not take a BotBridge seat (MatchStart had no assigned slot)"
                                    .to_string(),
                            );
                        };

                        let tank_count = usize::from(info.tank_count);
                        let mut new_battle = Battle::new_configured_round(
                            tank_count,
                            info.options,
                            info.fixed_maze,
                            info.seed,
                            info.spread_spawns,
                            info.team_2v2,
                        )
                        .map_err(|e| format!("failed to construct MatchStart battle: {e}"))?;

                        new_battle.start_mode(info.mode,info.seed,0);
                        let custom_teams = resolve_lobby_custom_teams(&lobby_seats, tank_count);
                        let has_custom_teams = custom_teams.is_some();
                        if let Some(ref teams) = custom_teams {
                            new_battle
                                .set_custom_teams(teams)
                                .map_err(|e| format!("failed to apply custom teams: {e}"))?;
                        }

                        max_bullets = info.options.battle.max_bullets.min(10);
                        brawl_mode = info.brawl_mode;
                        next_brawl_crate_tick = None;
                        last_input_byte = 0;
                        pending_team_msgs.clear();
                        saved_raw_events.clear();
                        last_queried_frame = None;
                        sent_frozen_zero = false;
                        bot_driver.on_match_start(
                            usize::from(slot),
                            info.options.battle,
                            info.seed,
                        );

                        if brawl_mode || info.mode!=tank_core::MatchMode::Classic || has_custom_teams {
                            let initial_tick = new_battle.tick();
                            match try_absorb_immediate_snapshot(
                                &mut conn,
                                &mut new_battle,
                                initial_tick,
                                brawl_mode,
                                &mut next_brawl_crate_tick,
                            ) {
                                Ok(_) => {}
                                Err(WsReadError::Closed) => {
                                    let scores = new_battle.scores().to_vec();
                                    bot_driver.send_end(&scores);
                                    return Ok(ConnectReport {
                                        thinking_budget: Some(budget),
                                        ws_url,
                                        room: room_id,
                                        slot,
                                        rounds_completed,
                                        ticks_simulated,
                                        bot_timeouts,
                                        scores,
                                    });
                                }
                                Err(WsReadError::Fatal(err)) => {
                                    bot_driver.send_end(new_battle.scores());
                                    return Err(err);
                                }
                            }
                        }

                        dispatch_bot_and_send_input(
                            &mut conn,
                            &mut bot_driver,
                            &new_battle,
                            slot,
                            max_bullets,
                            &mut pending_team_msgs,
                            &[],
                            tick_timeout,
                            &mut last_input_byte,
                            &mut bot_timeouts,
                            &mut last_queried_frame,
                            &mut sent_frozen_zero,
                        )?;
                        battle = Some(new_battle);
                    }
                    ServerMsg::StateSnapshot { tick, state_bytes } => {
                        let Some(slot) = my_slot else {
                            continue;
                        };
                        // Never rewind a newer observation for a delayed same-match snapshot.
                        if battle.as_ref().is_some_and(|b| tick < b.tick()) { continue; }
                        let updated = Battle::from_state_bytes(&state_bytes)
                            .map_err(|e| format!("failed to decode StateSnapshot at tick {tick}: {e}"))?;
                        let prev_round = battle.as_ref().map(Battle::round_number);
                        if prev_round.is_some() && prev_round != Some(updated.round_number()) {
                            last_input_byte = 0;
                            pending_team_msgs.clear();
                            next_brawl_crate_tick = None;
                            sent_frozen_zero = false;
                            bot_driver.on_round_reset(usize::from(slot), updated.round_number());
                        }
                        if brawl_mode {
                            if let Some(due) = decode_state_snapshot_brawl_due(&raw) {
                                next_brawl_crate_tick = Some(due);
                            }
                        }
                        let frame_key = (updated.round_number(), updated.tick());
                        let already_queried = last_queried_frame == Some(frame_key);
                        battle = Some(updated);
                        if !already_queried {
                            if let Some(ref b) = battle {
                                dispatch_bot_and_send_input(
                                    &mut conn,
                                    &mut bot_driver,
                                    b,
                                    slot,
                                    max_bullets,
                                    &mut pending_team_msgs,
                                    &[],
                                    tick_timeout,
                                    &mut last_input_byte,
                                    &mut bot_timeouts,
                                    &mut last_queried_frame,
                                    &mut sent_frozen_zero,
                                )?;
                            }
                        }
                    }
                    ServerMsg::TickBroadcast(frame) => {
                        let Some(slot) = my_slot else {
                            return Err("received TickBroadcast before Welcome".to_string());
                        };
                        let Some(b) = battle.as_mut() else {
                            return Err(format!(
                                "received TickBroadcast({}) before MatchStart",
                                frame.tick
                            ));
                        };

                        let expected_tick = b.tick() + 1;
                        if frame.tick > expected_tick {
                            eprintln!(
                                "[tank_arena connect] DESYNC at tick {}: missed server ticks (local_tick={}, expected={expected_tick})",
                                frame.tick,
                                b.tick()
                            );
                            let scores = b.scores().to_vec();
                            bot_driver.send_end(&scores);
                            conn.close_cleanly();
                            return Err(format!(
                                "tick gap desync at tick {} (expected {expected_tick})",
                                frame.tick
                            ));
                        }
                        if frame.tick < expected_tick {
                            continue;
                        }

                        let tank_count = b.tanks().len();
                        inputs_buf.clear();
                        for idx in 0..tank_count {
                            let byte = frame.inputs.get(idx).copied().unwrap_or(0);
                            inputs_buf.push(decode_input_byte(byte));
                            match mouse_aims.get(idx).copied().flatten() {
                                Some(m) if m.mode == 1 => {
                                    let p = Point::new(f64::from(m.x), f64::from(m.y));
                                    b.set_mouse_aim(idx, Some(p));
                                    b.set_remote_aim(idx, Some(p));
                                }
                                Some(m) if m.mode == 2 => {
                                    let p = Point::new(f64::from(m.x), f64::from(m.y));
                                    b.set_mouse_aim(idx, None);
                                    b.set_remote_aim(idx, Some(p));
                                }
                                _ => {
                                    b.set_mouse_aim(idx, None);
                                    b.set_remote_aim(idx, None);
                                }
                            }
                        }

                        let prev_round = b.round_number();
                        let new_tick = b
                            .step_into(&inputs_buf, &mut hits_buf)
                            .map_err(|e| format!("local simulation step failed at tick {}: {e}", frame.tick))?;
                        ticks_simulated = ticks_simulated.saturating_add(1);

                        let round_changed = b.round_number() != prev_round;
                        let expect_brawl_snapshot = brawl_mode && if round_changed {
                            next_brawl_crate_tick = None;
                            true
                        } else {
                            tank_net::finish_brawl_tick(b, &mut next_brawl_crate_tick)
                        };
                        let local_cs = b.state_checksum();
                        if let Some(server_cs) = frame.server_checksum {
                            if local_cs != server_cs {
                                eprintln!(
                                    "[tank_arena connect] DESYNC at tick {}: local_checksum={local_cs:#018x} != server_checksum={server_cs:#018x}",
                                    frame.tick
                                );
                                let scores = b.scores().to_vec();
                                bot_driver.send_end(&scores);
                                conn.close_cleanly();
                                return Err(format!(
                                    "state_checksum desync at tick {} (local {local_cs:#018x} != server {server_cs:#018x})",
                                    frame.tick
                                ));
                            }
                        }

                        // A missed worker observation must not surface as a delayed message.
                        pending_team_msgs.clear();
                        let my_id = usize::from(slot);
                        if !round_changed {
                        if let Some(my_team) = b.team_of(my_id) {
                            for m in net_team_msgs {
                                let from_id = usize::from(m.from);
                                if from_id != my_id && b.team_of(from_id) == Some(my_team) {
                                    if let Some(clean) = tank_core::sanitize_team_msg(&m.text) {
                                        pending_team_msgs.push(TeamMessageObs {
                                            from: from_id,
                                            tick: m.tick,
                                            text: clean,
                                        });
                                    }
                                }
                            }
                        }

                        }
                        saved_raw_events.clear();
                        if expect_brawl_snapshot && frame.server_checksum.is_none() {
                            saved_raw_events.extend_from_slice(b.last_events());
                            match try_absorb_immediate_snapshot(
                                &mut conn,
                                b,
                                new_tick,
                                brawl_mode,
                                &mut next_brawl_crate_tick,
                            ) {
                                Ok(_) => {}
                                Err(WsReadError::Closed) => {
                                    let scores = b.scores().to_vec();
                                    bot_driver.send_end(&scores);
                                    return Ok(ConnectReport {
                                        thinking_budget: Some(budget),
                                        ws_url,
                                        room: room_id,
                                        slot,
                                        rounds_completed,
                                        ticks_simulated,
                                        bot_timeouts,
                                        scores,
                                    });
                                }
                                Err(WsReadError::Fatal(err)) => {
                                    bot_driver.send_end(b.scores());
                                    return Err(err);
                                }
                            }
                        }

                        if round_changed {
                            rounds_completed = rounds_completed.saturating_add(1);
                            last_input_byte = 0;
                            pending_team_msgs.clear();
                            sent_frozen_zero = false;
                            bot_driver.on_round_reset(my_id, b.round_number());

                            if config.max_rounds.is_some_and(|max| rounds_completed >= max) {
                                let scores = b.scores().to_vec();
                                bot_driver.send_end(&scores);
                                conn.close_cleanly();
                                return Ok(ConnectReport {
                                    thinking_budget: Some(budget),
                                    ws_url,
                                    room: room_id,
                                    slot,
                                    rounds_completed,
                                    ticks_simulated,
                                    bot_timeouts,
                                    scores,
                                });
                            }
                        }

                        dispatch_bot_and_send_input(
                            &mut conn,
                            &mut bot_driver,
                            b,
                            slot,
                            max_bullets,
                            &mut pending_team_msgs,
                            &saved_raw_events,
                            tick_timeout,
                            &mut last_input_byte,
                            &mut bot_timeouts,
                            &mut last_queried_frame,
                            &mut sent_frozen_zero,
                        )?;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use tank_core::{CrateSettings, MazeOptions, WeaponKind};
    use tank_net::{
        decode_client_msg_ext, encode_tick_broadcast_ext, MatchStartInfo, MouseAimInput,
        NetTeamMsg, RoomConfig, TickFrame,
    };

    #[test]
    fn normalize_ws_url_accepts_all_plaintext_forms_and_rejects_tls() {
        assert_eq!(
            normalize_ws_url("ws://127.0.0.1:18080/ws").unwrap(),
            "ws://127.0.0.1:18080/ws"
        );
        assert_eq!(
            normalize_ws_url("ws://127.0.0.1:18080").unwrap(),
            "ws://127.0.0.1:18080/ws"
        );
        assert_eq!(
            normalize_ws_url("ws://127.0.0.1:18080/").unwrap(),
            "ws://127.0.0.1:18080/ws"
        );
        assert_eq!(
            normalize_ws_url("http://localhost:18080").unwrap(),
            "ws://localhost:18080/ws"
        );
        assert_eq!(
            normalize_ws_url("http://localhost:18080/custom_ws").unwrap(),
            "ws://localhost:18080/custom_ws"
        );
        assert_eq!(
            normalize_ws_url("127.0.0.1:18080").unwrap(),
            "ws://127.0.0.1:18080/ws"
        );
        assert_eq!(
            normalize_ws_url("localhost:9999").unwrap(),
            "ws://localhost:9999/ws"
        );
        assert_eq!(
            normalize_ws_url("[::1]:18080").unwrap(),
            "ws://[::1]:18080/ws"
        );

        let wss_err = normalize_ws_url("wss://example.com/ws").unwrap_err();
        assert!(wss_err.contains("ws://"));
        let https_err = normalize_ws_url("https://example.com").unwrap_err();
        assert!(https_err.contains("ws://"));
        assert!(normalize_ws_url("").is_err());
    }

    #[test]
    fn connect_rejects_when_welcome_assigns_spectator_slot_none() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let join = ws.read().unwrap();
            match join {
                Message::Binary(raw) => {
                    let (msg, _, _) = decode_client_msg_ext(&raw).unwrap();
                    assert!(matches!(
                        msg,
                        ClientMsg::JoinRoom {
                            role: SeatRole::BotBridge,
                            ..
                        }
                    ));
                }
                other => panic!("expected binary JoinRoom, got {other:?}"),
            }
            let welcome = ServerMsg::Welcome {
                client_id: 1,
                reconnect_token: 42,
                your_slot: None,
                is_host: false,
                room_id: "full_room".to_string(),
                config: RoomConfig::default(),
                seats: Vec::new(),
            };
            ws.send(Message::Binary(welcome.encode())).unwrap();
            let _ = ws.read();
        });

        let cfg = ConnectConfig {
            server: addr.to_string(),
            room: "full_room".to_string(),
            bot: BotSpec::Dummy,
            name: Some("TestBridge".to_string()),
            timeout_ms: 25,
            auto_ready: true,
            max_rounds: Some(1),
            portrait: None,
        };
        let err = run_connect(&cfg).unwrap_err();
        assert!(
            err.contains("could not take a BotBridge seat"),
            "unexpected error: {err}"
        );
        server.join().unwrap();
    }

    #[test]
    fn connect_detects_state_checksum_desync_and_includes_tick_number() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            // Read JoinRoom
            let _ = ws.read().unwrap();
            let seats = vec![
                LobbySeat {
                    slot: 0,
                    occupied: true,
                    connected: true,
                    role: SeatRole::Human,
                    ready: true,
                    name: "Host".to_string(),
                    team: None,
                },
                LobbySeat {
                    slot: 1,
                    occupied: true,
                    connected: true,
                    role: SeatRole::BotBridge,
                    ready: false,
                    name: "Bridge".to_string(),
                    team: None,
                },
            ];
            ws.send(Message::Binary(
                ServerMsg::Welcome {
                    client_id: 2,
                    reconnect_token: 99,
                    your_slot: Some(1),
                    is_host: false,
                    room_id: "desync_room".to_string(),
                    config: RoomConfig::default(),
                    seats,
                }
                .encode(),
            ))
            .unwrap();
            // Read SetReady
            let ready_msg = ws.read().unwrap();
            if let Message::Binary(raw) = ready_msg {
                let (m, _, _) = decode_client_msg_ext(&raw).unwrap();
                assert_eq!(m, ClientMsg::SetReady { ready: true });
            } else {
                panic!("expected SetReady");
            }

            let options = BattleSettings::default().with_crates(CrateSettings::default());
            ws.send(Message::Binary(
                ServerMsg::MatchStart(MatchStartInfo {
                    seed: 4399,
                    tank_count: 2,
                    fixed_maze: Some(MazeOptions {
                        width: 4,
                        height: 4,
                        open_dead_ends: false,
                    }),
                    options,
                    seat_names: vec!["Host".to_string(), "Bridge".to_string()],
                    your_slot: Some(1),
                    mode: tank_core::MatchMode::Classic, brawl_mode: false,
                    spread_spawns: false,
                    team_2v2: false,
                })
                .encode(),
            ))
            .unwrap();

            // Read tick 0 InputTick
            let _ = ws.read().unwrap();

            // Send tick 1 with deliberately wrong server_checksum
            ws.send(Message::Binary(
                ServerMsg::TickBroadcast(TickFrame {
                    tick: 1,
                    inputs: vec![0, 0],
                    server_checksum: Some(0xDEAD_BEEF_4399_0001),
                })
                .encode(),
            ))
            .unwrap();
            let _ = ws.read();
        });

        let cfg = ConnectConfig {
            server: format!("ws://{addr}"),
            room: "desync_room".to_string(),
            bot: BotSpec::Dummy,
            name: Some("Bridge".to_string()),
            timeout_ms: 25,
            auto_ready: true,
            max_rounds: None,
            portrait: None,
        };
        let err = run_connect(&cfg).unwrap_err();
        assert!(
            err.contains("state_checksum desync at tick 1"),
            "expected tick 1 desync error, got: {err}"
        );
        server.join().unwrap();
    }

    #[test]
    fn connect_reuses_previous_keys_on_slow_bot_and_bridges_mouse_aim_and_team_msgs() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        // Python bot:
        // - tick 0: fast reply with forward=true & say="ready_go"
        // - tick 1: sleeps 350ms (> 120ms budget) before replying backward=true; bridge must reuse forward=true!
        // - subsequent ticks: fast reply echoing observed team_msgs in `say` if any arrived.
        let py_bot = r#"python -u -c "import json,sys,time
for line in sys.stdin:
    d=json.loads(line)
    if d.get('type')=='end':
        break
    t=d['tick']
    r=d['round']
    tms=d.get('team_msgs',[])
    if t==0:
        print(json.dumps({'round':r,'tick':t,'forward':True,'say':'ready_go'}), flush=True)
    elif t==1:
        time.sleep(0.60)
        print(json.dumps({'round':r,'tick':t,'backward':True}), flush=True)
    else:
        say=('got:'+tms[0]['text']) if tms else None
        out={'round':r,'tick':t,'left':True}
        if say:
            out['say']=say
        print(json.dumps(out), flush=True)
""#;

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();

            // 1. JoinRoom
            let _ = ws.read().unwrap();

            // 4-player 2v2 match: slots 0 & 1 (team 0) vs slots 2 & 3 (team 1); BotBridge sits at slot 1.
            let seats: Vec<LobbySeat> = (0..4u8)
                .map(|s| LobbySeat {
                    slot: s,
                    occupied: true,
                    connected: true,
                    role: if s == 1 {
                        SeatRole::BotBridge
                    } else {
                        SeatRole::Human
                    },
                    ready: true,
                    name: format!("P{}", s + 1),
                    team: Some(u8::from(s >= 2)),
                })
                .collect();

            ws.send(Message::Binary(
                ServerMsg::Welcome {
                    client_id: 10,
                    reconnect_token: 777,
                    your_slot: Some(1),
                    is_host: false,
                    room_id: "team_room".to_string(),
                    config: RoomConfig {
                        max_tanks: 4,
                        team_2v2: true,
                        ..RoomConfig::default()
                    },
                    seats,
                }
                .encode(),
            ))
            .unwrap();

            // Read SetReady
            let _ = ws.read().unwrap();

            let options = BattleSettings::default().with_crates(CrateSettings::default());
            let fixed_maze = Some(MazeOptions {
                width: 6,
                height: 4,
                open_dead_ends: true,
            });
            let mut server_battle =
                Battle::new_configured_round(4, options, fixed_maze, 2026, true, true).unwrap();
            // Arm slot 0 with Laser just via normal simulation determinism — keep state bit-identical
            // without debug mutation (or send StateSnapshot if mutated). Let's test StateSnapshot at tick 0 too!
            assert!(server_battle.debug_set_weapon(0, WeaponKind::Laser));

            ws.send(Message::Binary(
                ServerMsg::MatchStart(MatchStartInfo {
                    seed: 2026,
                    tank_count: 4,
                    fixed_maze,
                    options,
                    seat_names: vec!["P1".into(), "P2".into(), "P3".into(), "P4".into()],
                    your_slot: Some(1),
                    mode: tank_core::MatchMode::Classic, brawl_mode: true,
                    spread_spawns: true,
                    team_2v2: true,
                })
                .encode(),
            ))
            .unwrap();
            ws.send(Message::Binary(
                ServerMsg::StateSnapshot {
                    tick: 0,
                    state_bytes: server_battle.to_state_bytes(),
                }
                .encode(),
            ))
            .unwrap();

            // Read tick 0 InputTick from BotBridge: expect forward=true (0x01) and say="ready_go"
            let mut bridge_latest_input: u8;
            let mut saw_ready_go = false;
            let mut saw_echoed_team_msg = false;
            let mut tick1_reused_forward = false;

            match ws.read().unwrap() {
                Message::Binary(raw) => {
                    let (msg, _, say) = decode_client_msg_ext(&raw).unwrap();
                    match msg {
                        ClientMsg::InputTick {
                            tick, input_byte, ..
                        } => {
                            assert_eq!(tick, 0);
                            assert_eq!(input_byte, 0x01, "tick 0 should be forward (0x01)");
                            bridge_latest_input = input_byte;
                        }
                        other => panic!("expected InputTick(0), got {other:?}"),
                    }
                    if say.as_deref() == Some("ready_go") {
                        saw_ready_go = true;
                    }
                }
                other => panic!("expected binary InputTick(0), got {other:?}"),
            }

            let mut hits = Vec::new();
            for step in 1..=6u64 {
                // Slot 0 uses classic mouse control (mode=1) to verify 0-desync mouse_aim parity!
                let mouse_aims = vec![
                    MouseAimInput::new(1, 200.0 + step as f64 * 5.0, 140.0),
                    None,
                    MouseAimInput::new(2, 80.0, 90.0),
                    None,
                ];
                let raw_inputs = vec![0u8, bridge_latest_input, 0u8, 0u8];
                let decoded_inputs: Vec<TankInput> =
                    raw_inputs.iter().copied().map(decode_input_byte).collect();
                for (idx, m_opt) in mouse_aims.iter().copied().enumerate() {
                    match m_opt {
                        Some(m) if m.mode == 1 => {
                            let p = Point::new(f64::from(m.x), f64::from(m.y));
                            server_battle.set_mouse_aim(idx, Some(p));
                            server_battle.set_remote_aim(idx, Some(p));
                        }
                        Some(m) if m.mode == 2 => {
                            let p = Point::new(f64::from(m.x), f64::from(m.y));
                            server_battle.set_mouse_aim(idx, None);
                            server_battle.set_remote_aim(idx, Some(p));
                        }
                        _ => {
                            server_battle.set_mouse_aim(idx, None);
                            server_battle.set_remote_aim(idx, None);
                        }
                    }
                }
                server_battle.step_into(&decoded_inputs, &mut hits).unwrap();
                let cs = server_battle.state_checksum();

                // On step 4 (after slow tick 1 has finished), send both a teammate msg (from=0)
                // and an enemy msg (from=2) to verify team filtering!
                let team_msgs = if step == 4 {
                    vec![
                        NetTeamMsg {
                            from: 2,
                            tick: 4,
                            text: "enemy_secret".to_string(),
                        },
                        NetTeamMsg {
                            from: 0,
                            tick: 4,
                            text: "rush_mid".to_string(),
                        },
                    ]
                } else {
                    Vec::new()
                };

                let frame = TickFrame {
                    tick: step,
                    inputs: raw_inputs,
                    server_checksum: Some(cs),
                };
                let wire = encode_tick_broadcast_ext(&frame, &mouse_aims, &team_msgs);
                ws.send(Message::Binary(wire)).unwrap();

                match ws.read().unwrap() {
                    Message::Binary(raw) => {
                        let (msg, _, say) = decode_client_msg_ext(&raw).unwrap();
                        if let ClientMsg::InputTick {
                            tick, input_byte, ..
                        } = msg
                        {
                            assert_eq!(tick, step);
                            if step == 1 {
                                assert_eq!(
                                    input_byte, 0x01,
                                    "slow reply on tick 1 must reuse previous frame forward=true (0x01)"
                                );
                                tick1_reused_forward = true;
                            }
                            if let Some(s) = say {
                                assert!(
                                    !s.contains("enemy_secret"),
                                    "must never leak enemy team msg: {s}"
                                );
                                if s == "got:rush_mid" {
                                    saw_echoed_team_msg = true;
                                }
                            }
                            bridge_latest_input = input_byte;
                        }
                    }
                    other => panic!("expected InputTick({step}), got {other:?}"),
                }

                if step == 2 {
                    // Allow the 600ms slow tick 1 worker calculation to finish before step 4 tests team_msgs
                    thread::sleep(Duration::from_millis(640));
                }
            }

            let _ = ws.close(None);
            let _ = ws.flush();
            let _ = ws.read();
            assert!(saw_ready_go, "server must receive BotAction.say on tick 0");
            assert!(
                tick1_reused_forward,
                "bridge must reuse previous keys when bot exceeds timeout_ms"
            );
            assert!(
                saw_echoed_team_msg,
                "bot must receive teammate msg `rush_mid` in TickObservation.team_msgs"
            );
        });

        let cfg = ConnectConfig {
            server: addr.to_string(),
            room: "team_room".to_string(),
            bot: BotSpec::Command(py_bot.to_string()),
            name: Some("PyBridge".to_string()),
            timeout_ms: 300,
            auto_ready: true,
            max_rounds: None,
            portrait: None,
        };
        let report = run_connect(&cfg).expect("connect session should complete cleanly on Close");
        assert_eq!(report.slot, 1);
        assert_eq!(report.ticks_simulated, 6);
        assert!(
            report.bot_timeouts >= 1,
            "expected at least 1 timeout from slow tick 1, got {}",
            report.bot_timeouts
        );
        server.join().unwrap();
    }

    #[test]
    fn connect_syncs_next_brawl_crate_tick_from_state_snapshot_trailer() {
        run_brawl_bridge_fixture(0,3,false);
        for delay in [0,60] {
            run_brawl_bridge_fixture(delay,10,true);
            run_brawl_bridge_fixture(delay,1,true);
        }
    }

    fn run_brawl_bridge_fixture(delay_ms:u64, cap:usize, audit:bool) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let _ = ws.read().unwrap(); // JoinRoom

            let seats = vec![
                LobbySeat {
                    slot: 0,
                    occupied: true,
                    connected: true,
                    role: SeatRole::Human,
                    ready: true,
                    name: "Host".to_string(),
                    team: None,
                },
                LobbySeat {
                    slot: 1,
                    occupied: true,
                    connected: true,
                    role: SeatRole::BotBridge,
                    ready: false,
                    name: "Bridge".to_string(),
                    team: None,
                },
            ];
            ws.send(Message::Binary(
                ServerMsg::Welcome {
                    client_id: 2,
                    reconnect_token: 99,
                    your_slot: Some(1),
                    is_host: false,
                    room_id: "brawl_due_room".to_string(),
                    config: RoomConfig {
                        brawl_mode: true,
                        ..RoomConfig::default()
                    },
                    seats,
                }
                .encode(),
            ))
            .unwrap();
            let _ = ws.read().unwrap(); // SetReady

            let options =
                BattleSettings::default().with_crates(CrateSettings::new(cap, if audit {1.} else {0.05}));
            let mut server_battle = Battle::new_configured_round(
                2,
                options,
                Some(MazeOptions {
                    width: if audit {10} else {5},
                    height: if audit {7} else {4},
                    open_dead_ends: !audit,
                }),
                4399,
                audit,
                false,
            )
            .unwrap();
            let mut hits = Vec::new();
            while !server_battle.first_crate_wave_done() {
                server_battle
                    .step_into(&[TankInput::default(), TankInput::default()], &mut hits)
                    .unwrap();
            }
            if audit {
                assert_eq!(server_battle.tick()+tank_core::BRAWL_CRATE_INTERVAL_TICKS, 502);
                while server_battle.tick()<499 {
                    server_battle.step_into(&[TankInput::default();2],&mut hits).unwrap();
                }
            }
            let snap_tick = server_battle.tick();
            // Schedule brawl crate 3 ticks after `snap_tick` (NOT `snap_tick + 1 + 50`):
            // without decoding the snapshot trailer, client would guess `snap_tick + 51`,
            // fail to absorb the brawl crate snapshot on `due_tick`, and desync on `due_tick + 1`!
            let due_tick = snap_tick + 3;

            ws.send(Message::Binary(
                ServerMsg::MatchStart(MatchStartInfo {
                    seed: 4399,
                    tank_count: 2,
                    fixed_maze: Some(MazeOptions {
                        width: if audit {10} else {5},
                        height: if audit {7} else {4},
                        open_dead_ends: !audit,
                    }),
                    options,
                    seat_names: vec!["Host".to_string(), "Bridge".to_string()],
                    your_slot: Some(1),
                    mode: tank_core::MatchMode::Classic, brawl_mode: true,
                    spread_spawns: audit,
                    team_2v2: false,
                })
                .encode(),
            ))
            .unwrap();
            // Send mid-round StateSnapshot with trailer carrying `Some(due_tick)`.
            ws.send(Message::Binary(tank_net::encode_state_snapshot_ext(
                snap_tick,
                server_battle.to_state_bytes(),
                Some(due_tick),
            )))
            .unwrap();
            // Drain initial InputTick(0) (if MatchStart fired before StateSnapshot was popped)
            // and InputTick(snap_tick) so tick-by-tick lockstep reads below are 1:1.
            loop {
                match ws.read().unwrap() {
                    Message::Binary(raw) => {
                        let (msg, _, _) = decode_client_msg_ext(&raw).unwrap();
                        if let ClientMsg::InputTick { tick, .. } = msg {
                            if tick == snap_tick {
                                break;
                            }
                        }
                    }
                    other => panic!("expected binary InputTick, got {other:?}"),
                }
            }

            for t in (snap_tick + 1)..=(due_tick + 2) {
                server_battle
                    .step_into(&[TankInput::default(), TankInput::default()], &mut hits)
                    .unwrap();
                let broadcast_snap = t == due_tick;
                if broadcast_snap {
                    let success = server_battle.debug_spawn_crate();
                    if audit { assert_eq!(success,cap>1); }
                }
                let server_checksum = (!broadcast_snap).then(|| server_battle.state_checksum());
                ws.send(Message::Binary(
                    ServerMsg::TickBroadcast(TickFrame {
                        tick: t,
                        inputs: vec![0, 0],
                        server_checksum,
                    })
                    .encode(),
                ))
                .unwrap();
                if broadcast_snap {
                    thread::sleep(Duration::from_millis(delay_ms));
                    ws.send(Message::Binary(tank_net::encode_state_snapshot_ext(
                        t,
                        server_battle.to_state_bytes(),
                        Some(t + tank_core::BRAWL_CRATE_INTERVAL_TICKS),
                    )))
                    .unwrap();
                }
                match ws.read().unwrap() {
                    Message::Binary(raw) => {
                        let (msg, _, _) = decode_client_msg_ext(&raw).unwrap();
                        match msg {
                            ClientMsg::InputTick { tick, input_byte, .. } => {
                                assert_eq!(tick,t);
                                if audit {
                                    // Bit 0 = one spawn; bit 1 = duplicate; bit 3 = two visible crates.
                                    let expected = if cap == 1 || t < due_tick {0}
                                        else if t == due_tick {9} else {8};
                                    assert_eq!(input_byte,expected,"tick={t} delay={delay_ms} cap={cap}");
                                }
                            }
                            other => panic!("expected InputTick({t}), got {other:?}"),
                        }
                    }
                    other => panic!("expected binary InputTick({t}), got {other:?}"),
                }
            }

            let _ = ws.close(None);
            let _ = ws.flush();
            let _ = ws.read();
        });

        let cfg = ConnectConfig {
            server: format!("ws://{addr}"),
            room: "brawl_due_room".to_string(),
            bot: if audit {
                BotSpec::Command(r#"python -u -c "import sys,json
for line in sys.stdin:
 o=json.loads(line)
 if o['type']=='end': break
 n=sum(e['kind']=='crate_spawned' for e in o['events'])
 print(json.dumps(dict(tick=o['tick'],round=o['round'],forward=n==1,backward=n>1,right=len(o['crates'])==2)),flush=True)""#.into())
            } else { BotSpec::Dummy },
            name: Some("Bridge".to_string()),
            timeout_ms: 250,
            auto_ready: true,
            max_rounds: None,
            portrait: None,
        };
        let report = run_connect(&cfg).expect("brawl due trailer must prevent snapshot desync");
        assert_eq!(report.ticks_simulated, 5);
        assert_eq!(report.bot_timeouts,0);
        server.join().unwrap();
    }
}
