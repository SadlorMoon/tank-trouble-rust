//! Pure-4399 multi-room lobby, reconnect seat reclaiming, and 25Hz authoritative simulation.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc as std_mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tank_ai::{LaikaBot, WorldThreats};
use tank_arena::{
    build_tick_observation_with_team_msgs, SubprocessBot, TeamMessageObs, TickObservation,
};
use tank_core::{
    Battle, CrateSettings, Hit, MazeOptions, Point, RenderSnapshot, RoundRecorder,
    SimEvent, TankInput, MAX_TANKS,
};
use tank_net::{
    decode_input_byte, encode_input_byte, encode_state_snapshot_ext, encode_tick_display,
    encode_tick_broadcast_with_mouse, ClientMsg, ExpectedSeatSpec, HostAction, LobbySeat,
    MatchStartInfo, MouseAimInput, NetTeamMsg, RoomConfig, SeatRole, ServerMsg, TickFrame,
    MAX_PLAYERS, portrait_bytes_ok,
};
use tokio::sync::mpsc;
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::bots;
use crate::telemetry::{
    now_unix_ms, save_recorded_replay, LiveRoomStats, LiveSeatStats, RoundKillSummary,
    RoundPlayerSummary, ServerRoundRecord, TelemetryStore,
};

const CHECKSUM_INTERVAL_TICKS: u64 = 25;
const CHECKSUM_RING_CAPACITY: usize = 64;
/// Web & online server rooms remain capped at 8 tanks for low-bandwidth browser play.
const MAX_SERVER_ROOM_TANKS: usize = 8;
/// Keep an active match alive with zero connected humans for 120 seconds before reaping.
const EMPTY_MATCH_IDLE_SECS: u64 = 120;
const SUBPROCESS_BOT_TIMEOUT: Duration = Duration::from_millis(tank_arena::DEFAULT_BOT_TIMEOUT_MS);
/// Shared per-tick deadline across all parallel Python subprocess bots (keeps 25Hz = 40ms rock-solid).
const PARALLEL_BOT_TICK_DEADLINE: Duration = SUBPROCESS_BOT_TIMEOUT;

#[derive(Clone, Debug)]
pub(crate) enum OutboundFrame {
    Binary(Arc<Vec<u8>>),
    Pong(Vec<u8>),
}

impl OutboundFrame {
    pub(crate) fn from_msg(msg: &ServerMsg) -> Self {
        Self::Binary(Arc::new(msg.encode()))
    }

    pub(crate) fn from_raw(bytes: Vec<u8>) -> Self {
        Self::Binary(Arc::new(bytes))
    }
}

pub(crate) enum RoomCommand {
    Join {
        ack: tokio::sync::oneshot::Sender<bool>,
        client_id: u32,
        player_name: String,
        role: SeatRole,
        reconnect_token: Option<u128>,
        fallback_token: u128,
        tx: mpsc::Sender<OutboundFrame>,
    },
    ClientMessage {
        client_id: u32,
        msg: ClientMsg,
        mouse_aim: Option<MouseAimInput>,
        say: Option<String>,
        display: Vec<tank_core::DisplayEvent>,
    },
    Disconnect {
        client_id: u32,
    },
}

// One counter, not an unbounded packet queue. Directions and aim never enter this queue.
#[derive(Clone, Copy, Debug, Default)]
struct HumanFireEdges {
    presses: u8,
    emitted_down: bool,
}

impl HumanFireEdges {
    const MAX_PRESSES: u8 = 8;

    fn note_input(&mut self, old: u8, new: u8) {
        if old & 16 == 0 && new & 16 != 0 {
            self.presses = (self.presses + 1).min(Self::MAX_PRESSES);
        }
    }

    fn sample(&mut self, latest: u8) -> u8 {
        let fire = if self.presses != 0 {
            if self.emitted_down {
                false // distinct presses always have a release between them
            } else {
                self.presses -= 1;
                true
            }
        } else {
            latest & 16 != 0
        };
        self.emitted_down = fire;
        (latest & 15) | if fire { 16 } else { 0 }
    }
}

#[derive(Clone, Debug)]
struct SeatState {
    slot: u8,
    occupied: bool,
    connected: bool,
    role: SeatRole,
    ready: bool,
    name: String,
    client_id: Option<u32>,
    reconnect_token: Option<u128>,
    latest_input: u8,
    fire_edges: HumanFireEdges,
    latest_mouse_aim: Option<MouseAimInput>,
    pending_say: Option<String>,
    bot_kind: Option<u8>,
    team: Option<u8>,
    /// The seat holder's portrait picture, as sent; kept through a reconnect.
    portrait: Option<Arc<Vec<u8>>>,
}

impl SeatState {
    fn summary_role(&self) -> &'static str {
        if self.bot_kind.is_some() { return "bot"; }
        match self.role {
            SeatRole::Human => "human",
            SeatRole::BotBridge => "bot_bridge",
            SeatRole::ServerLaika => "bot",
            SeatRole::Spectator => "spectator",
        }
    }

    fn empty(slot: u8) -> Self {
        Self {
            slot,
            occupied: false,
            connected: false,
            role: SeatRole::Human,
            ready: false,
            name: String::new(),
            client_id: None,
            reconnect_token: None,
            latest_input: 0,
            fire_edges: HumanFireEdges::default(),
            latest_mouse_aim: None,
            pending_say: None,
            bot_kind: None,
            team: None,
            portrait: None,
        }
    }

    fn clear(&mut self) {
        self.occupied = false;
        self.connected = false;
        self.role = SeatRole::Human;
        self.ready = false;
        self.name.clear();
        self.client_id = None;
        self.reconnect_token = None;
        self.latest_input = 0;
        self.fire_edges = HumanFireEdges::default();
        self.latest_mouse_aim = None;
        self.pending_say = None;
        self.bot_kind = None;
        self.team = None;
        self.portrait = None;
    }

    fn is_server_bot(&self) -> bool {
        self.occupied && self.bot_kind.is_some()
    }

    fn to_lobby_seat(&self) -> LobbySeat {
        LobbySeat {
            slot: self.slot,
            occupied: self.occupied,
            connected: self.connected,
            role: self.role,
            ready: self.ready,
            name: self.name.clone(),
            team: self.team,
        }
    }
}

struct ConnectedClient {
    // None is not enough: unsuccessful reclaims, overflow and ordinary spectators are distinct.
    formal_spectator: bool,
    next_snapshot: Option<std::time::Instant>,
    slot: Option<u8>,
    tx: mpsc::Sender<OutboundFrame>,
    /// Sent `SetPortrait` at least once, so it understands `ServerMsg::Portrait`.
    portraits: bool,
    /// When this client last changed its seat's portrait.
    portrait_changed_at: Option<Instant>,
}

enum BotWorkerMsg {
    Step {
        tick: u64,
        start: Instant,
        obs: Box<TickObservation>,
    },
    End(Vec<u64>),
}

/// Non-blocking per-slot worker thread wrapping a `SubprocessBot` so 7 Python bots in 8P Brawl
/// execute concurrently within one shared tick deadline without blocking Tokio worker threads.
/// One worker reply: tick, input, say, thought, arrival time.
type BotReply = (u64, Option<TankInput>, Option<String>, Option<String>, Instant);

struct AsyncServerBot {
    req_tx: Option<std_mpsc::SyncSender<BotWorkerMsg>>,
    resp_rx: mpsc::UnboundedReceiver<BotReply>,
    inbox: Vec<TeamMessageObs>,
    pending_reply_say: Option<String>,
    pending_reply_thought: Option<String>,
    discard_inflight_say: bool,
    expired: bool,
    reply_deadline: Option<Instant>,
    last_input: TankInput,
    in_flight_tick: Option<u64>,
    dead: bool,
}

impl AsyncServerBot {
    fn new(slot: usize, mut sub: SubprocessBot) -> Self {
        let (req_tx, req_rx) = std_mpsc::sync_channel::<BotWorkerMsg>(1);
        let (resp_tx, resp_rx) = mpsc::unbounded_channel::<(u64, Option<TankInput>, Option<String>, Option<String>, Instant)>();
        let _ = thread::Builder::new()
            .name(format!("tank-bot-{slot}"))
            .spawn(move || {

                while let Ok(msg) = req_rx.recv() {
                    match msg {
                        BotWorkerMsg::Step { tick, start, obs } => {
                            let outcome = sub.step_outcome_since(&obs, start.into_std());
                            if !sub.is_alive() {
                                break;
                            }
                            if resp_tx.send((tick, (!outcome.timed_out).then_some(outcome.input), outcome.say, outcome.thought, sub.last_received_at().map(Instant::from_std).unwrap_or_else(Instant::now))).is_err() {
                                break;
                            }
                        }
                        BotWorkerMsg::End(scores) => {
                            sub.send_end(&scores);
                            break;
                        }
                    }
                }
            });
        Self {
            req_tx: Some(req_tx),
            resp_rx,
            inbox: Vec::new(),
            pending_reply_say: None,
            pending_reply_thought: None,
            discard_inflight_say: false, expired: false, reply_deadline: None,
            last_input: TankInput::default(),
            in_flight_tick: None,
            dead: false,
        }
    }

    fn is_dead(&self) -> bool {
        self.dead
    }

    fn reset_comms(&mut self) {
        self.inbox.clear();
        self.pending_reply_say = None;
        self.pending_reply_thought = None;
        self.discard_inflight_say = self.in_flight_tick.is_some();
    }

    fn accept_reply(&mut self, tick: u64, inp: Option<TankInput>, say: Option<String>, thought: Option<String>, delivered: Instant) {
        if self.in_flight_tick == Some(tick) {
            self.in_flight_tick = None;
            if self.expired || self.reply_deadline.take().is_some_and(|deadline| delivered > deadline) { self.expired = false; return; }
            let Some(inp) = inp else { return; };
            self.last_input = inp;
            if !self.discard_inflight_say {
                self.pending_reply_say = say;
                self.pending_reply_thought = thought;
            }
            self.discard_inflight_say = false;
        }
    }

    fn drain_late_replies(&mut self) {
        loop {
            match self.resp_rx.try_recv() {
                Ok((tick, inp, say, thought, delivered)) => self.accept_reply(tick, inp, say, thought, delivered),
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    self.dead = true;
                    self.in_flight_tick = None;
                    break;
                }
            }
        }
    }

    fn dispatch(&mut self, tick: u64, obs: TickObservation) -> bool {
        self.drain_late_replies();
        if self.dead || self.in_flight_tick.is_some() {
            return false;
        }
        let Some(tx) = &self.req_tx else {
            self.dead = true;
            return false;
        };
        let start = Instant::now();
        match tx.try_send(BotWorkerMsg::Step {
            tick, start,
            obs: Box::new(obs),
        }) {
            Ok(()) => {
                self.in_flight_tick = Some(tick);
                self.reply_deadline = Some(start + SUBPROCESS_BOT_TIMEOUT);
                true
            }
            Err(std_mpsc::TrySendError::Disconnected(_)) => {
                self.dead = true;
                false
            }
            Err(std_mpsc::TrySendError::Full(_)) => false,
        }
    }

    async fn collect_until(&mut self, target_tick: u64, deadline: Instant) -> TankInput {
        self.drain_late_replies();
        if self.dead {
            return TankInput::default();
        }
        if self.in_flight_tick != Some(target_tick) {
            return self.last_input;
        }
        loop {
            // The extra handoff interval is not an extension of reply_deadline.
            match time::timeout_at(deadline + Duration::from_millis(2), self.resp_rx.recv()).await {
                Ok(Some((tick, inp, say, thought, delivered))) => {
                    self.accept_reply(tick, inp, say, thought, delivered);
                    if tick == target_tick {
                        return self.last_input;
                    }
                }
                Ok(None) => {
                    self.dead = true;
                    self.in_flight_tick = None;
                    return TankInput::default();
                }
                Err(_) => {
                    self.expired = true;
                    return self.last_input;
                }
            }
        }
    }

    fn send_end(&mut self, scores: &[u64]) {
        if let Some(tx) = self.req_tx.take() {
            if let Err(std_mpsc::TrySendError::Full(end)) = tx.try_send(BotWorkerMsg::End(scores.to_vec())) {
                // The worker has at most one queued observation and a bounded step deadline.
                // Don't block the Tokio room thread when that observation has not yet been read.
                thread::spawn(move || { let _ = tx.send(end); });
            }
        }
    }
}

// At most one per seat; boxing the Laika state would only add an indirection.
#[allow(clippy::large_enum_variant)]
enum ServerBot {
    Laika(LaikaBot),
    Subprocess(AsyncServerBot),
}

/// Only the room, never a wire message, can replace a registered controller.
enum PendingProfile {
    Register(tank_core::BotProfile),
    Takeover(tank_core::BotProfile),
}

fn bot_profile(root: &Path, kind: u8) -> Option<tank_core::BotProfile> {
    let spec = bots::resolve_bot_spec(root, kind)?;
    Some(tank_core::BotProfile::new(&spec.name, &spec.author, &spec.version, &spec.color))
}

struct ActiveMatch {
    room_id: String,
    repo_root: PathBuf,
    auto_record: bool,
    seed: u64,
    tank_count: usize,
    fixed_maze: Option<MazeOptions>,
    options: tank_core::BattleOptions,
    seat_names: Vec<String>,
    seat_roles: Vec<&'static str>,
    seat_teams: Vec<Option<u8>>,
    segmented: bool,
    #[cfg(test)]
    segment_ticks: Option<u32>,
    brawl_mode: bool,
    spread_spawns: bool,
    team_2v2: bool,
    next_brawl_crate_tick: Option<u64>,
    round_start_tick: u64,
    prev_scores: Vec<u64>,
    battle: Battle,
    recorder: RoundRecorder,
    round_kills: Vec<RoundKillSummary>,
    snapshot: RenderSnapshot,
    world_threats: WorldThreats,
    server_bots: Vec<Option<ServerBot>>,
    has_server_bots: bool,
    has_laika: bool,
    hits_buf: Vec<Hit>,
    inputs_buf: Vec<TankInput>,
    input_bytes_buf: Vec<u8>,
    mouse_aims_buf: Vec<Option<MouseAimInput>>,
    display: tank_core::DisplayBoard,
    display_changes: Vec<tank_core::DisplayEvent>,
    pending_profile: [Option<PendingProfile>; MAX_TANKS],
    pending_thought: [Option<String>; MAX_TANKS],
    last_say_tick: [Option<u64>; MAX_TANKS],
    last_step_team_msgs: Vec<(u8, NetTeamMsg)>,
    checksum_ring: VecDeque<(u64, u64)>,
    /// Seat pictures as they stand, saved with each replay.
    replay_portraits: Vec<(u8, Arc<Vec<u8>>)>,
}

fn background_io(task: impl FnOnce() + Send + 'static) {
    if let Ok(handle)=tokio::runtime::Handle::try_current() { handle.spawn_blocking(task); } else { task(); }
}

impl Drop for ActiveMatch {
    fn drop(&mut self) {
        if let Some(write) = self.prepare_replay_save(25, "_partial") { background_io(move || { write(); }); }
        let scores = self.battle.scores();
        for bot in self.server_bots.iter_mut().flatten() {
            if let ServerBot::Subprocess(sub) = bot {
                sub.send_end(scores);
            }
        }
    }
}

impl ActiveMatch {
    fn prepare_replay_save(&self, min_ticks: u32, tag_suffix: &str) -> Option<Box<dyn FnOnce() -> Option<String> + Send>> {
        if !self.auto_record {
            return None;
        }
        let min_ticks = if self.segmented { 1 } else { min_ticks };
        let replay = self.recorder.build_replay(min_ticks).or_else(|| {
            if self.recorder.overflowed() { eprintln!("[tank_server] replay recorder overflow"); }
            None
        })?;
        let mut replay = replay;
        replay.portraits = self
            .replay_portraits
            .iter()
            .filter(|(slot, p)| usize::from(*slot) < self.tank_count && p.len() <= tank_core::MAX_REPLAY_PORTRAIT_BYTES)
            .map(|(slot, p)| (*slot, p.to_vec()))
            .collect();
        let tag = format!(
            "srv_{}_r{}{}",
            self.room_id,
            self.recorder.round_number(),
            tag_suffix
        );
        let root=self.repo_root.clone();
        Some(Box::new(move || { let bytes=replay.encode().ok()?; match save_recorded_replay(&root, &tag, &bytes) {
            Ok(filename) => Some(filename),
            Err(err) => {
                eprintln!("[tank_server] failed to save replay ({tag}): {err}");
                None
            }
        }}))
    }

    fn record_checksum(&mut self, tick: u64, checksum: u64) {
        if self.checksum_ring.len() >= CHECKSUM_RING_CAPACITY {
            self.checksum_ring.pop_front();
        }
        self.checksum_ring.push_back((tick, checksum));
    }

    fn lookup_checksum(&self, tick: u64) -> Option<u64> {
        self.checksum_ring
            .iter()
            .rev()
            .find_map(|&(t, sum)| (t == tick).then_some(sum))
    }

    fn apply_brawl_loadout(&mut self) {
        self.next_brawl_crate_tick = None;
    }

    fn match_start_info(&self, your_slot: Option<u8>) -> MatchStartInfo {
        MatchStartInfo {
            seed: self.seed,
            tank_count: self.tank_count as u8,
            fixed_maze: self.fixed_maze,
            options: self.options,
            seat_names: self.seat_names.clone(),
            your_slot,
            mode: self.battle.mode(),
            brawl_mode: self.brawl_mode,
            spread_spawns: self.spread_spawns,
            team_2v2: self.team_2v2,
        }
    }

    fn visible_to(&self, client: &ConnectedClient, event: &tank_core::DisplayEvent) -> bool {
        matches!(event, tank_core::DisplayEvent::Profile {..})
            || client.formal_spectator
            || client.slot.is_some_and(|s| {
                usize::from(s) == event.slot() || self.battle.team_of(usize::from(s))
                    .is_some_and(|team| Some(team) == self.battle.team_of(event.slot()))
            })
    }

    fn encode_snapshot_frame(&self) -> OutboundFrame {
        self.snapshot_for(None)
    }

    // A shared packet is intrinsically public. Only a directed resync may carry private state.
    fn snapshot_for(&self, client: Option<&ConnectedClient>) -> OutboundFrame {
        let mut raw = encode_state_snapshot_ext(
            self.battle.tick(),
            self.battle.to_state_bytes(),
            self.next_brawl_crate_tick,
        );
        let mut data = self.display.snapshot(self.battle.tick());
        data.retain(|e| matches!(e,tank_core::DisplayEvent::Profile {..})
            || client.is_some_and(|c| self.visible_to(c, e)));
        tank_net::append_display(&mut raw, &data);
        OutboundFrame::from_raw(raw)
    }
}

/// Core pure-4399 room state machine (usable both by the async WebSocket room actor
/// and directly in deterministic headless latency/bandwidth benchmarks).
pub struct Room {
    room_id: String,
    tick_hz: u32,
    repo_root: PathBuf,
    telemetry: Option<Arc<TelemetryStore>>,
    auto_record: bool,
    config: RoomConfig,
    seats: Vec<SeatState>,
    clients: HashMap<u32, ConnectedClient>,
    host_client_id: Option<u32>,
    active_match: Option<ActiveMatch>,
    idle_match_ticks: u64,
    /// Slots whose portrait the clients were last told about, so a vacated seat's
    /// picture is cleared on their screens too.
    portrait_shown: Vec<Option<Arc<Vec<u8>>>>,
}

/// Least time between two portrait changes from one client.
const PORTRAIT_MIN_INTERVAL: Duration = Duration::from_secs(2);

impl Room {
    pub fn new(room_id: String, tick_hz: u32) -> Self {
        Self::with_repo_root(room_id, tick_hz, bots::resolve_repo_root(None))
    }

    pub fn with_repo_root(room_id: String, tick_hz: u32, repo_root: PathBuf) -> Self {
        Self::with_repo_root_and_telemetry(room_id, tick_hz, repo_root, None)
    }

    pub(crate) fn with_repo_root_and_telemetry(
        room_id: String,
        tick_hz: u32,
        repo_root: PathBuf,
        telemetry: Option<Arc<TelemetryStore>>,
    ) -> Self {
        let config = RoomConfig::default();
        let seats = (0..config.max_tanks).map(SeatState::empty).collect();
        Self {
            room_id,
            tick_hz: tick_hz.max(1),
            repo_root,
            telemetry,
            auto_record: false,
            config,
            seats,
            clients: HashMap::new(),
            host_client_id: None,
            active_match: None,
            idle_match_ticks: 0,
            portrait_shown: vec![None; MAX_TANKS],
        }
    }

    pub(crate) fn with_auto_record(mut self, enabled: bool) -> Self {
        self.auto_record = enabled;
        self
    }

    pub fn has_active_match(&self) -> bool {
        self.active_match.is_some()
    }

    pub fn current_tick(&self) -> u64 {
        self.active_match
            .as_ref()
            .map_or(0, |m| m.battle.tick())
    }

    pub fn config(&self) -> RoomConfig {
        self.config
    }

    /// Headless helper: configure a room with 1 local human seat + `(total_tanks - 1)` ServerLaika
    /// bots and immediately start a pure-4399 match with `seed`.
    pub fn new_headless_benchmark(total_tanks: u8, seed: u64) -> Result<Self, String> {
        let total_tanks = total_tanks.clamp(2, MAX_SERVER_ROOM_TANKS as u8);
        let mut room = Self::new(format!("bench-{total_tanks}p"), 25);
        room.config.max_tanks = total_tanks;
        room.seats = (0..total_tanks).map(SeatState::empty).collect();
        room.seats[0] = SeatState {
            slot: 0,
            occupied: true,
            connected: true,
            role: SeatRole::Human,
            ready: true,
            name: "BenchP1".to_string(),
            client_id: Some(1),
            reconnect_token: Some(1),
            latest_input: 0,
            fire_edges: HumanFireEdges::default(),
            latest_mouse_aim: None,
            pending_say: None,
            bot_kind: None,
            team: None,
            portrait: None,
        };
        for slot in 1..total_tanks {
            room.seats[slot as usize] = SeatState {
                slot,
                occupied: true,
                connected: true,
                role: SeatRole::ServerLaika,
                ready: true,
                name: format!("Laika-{slot}"),
                client_id: None,
                reconnect_token: None,
                latest_input: 0,
                fire_edges: HumanFireEdges::default(),
                latest_mouse_aim: None,
                pending_say: None,
                bot_kind: Some(0),
                team: None,
                portrait: None,
            };
        }
        room.start_match_inner(Some(seed))?;
        Ok(room)
    }

    /// Headless helper: set the latest 1-byte input for a human slot.
    pub fn set_slot_input(&mut self, slot: usize, input_byte: u8) {
        if let Some(seat) = self.seats.get_mut(slot) {
            if seat.role == SeatRole::Human {
                seat.fire_edges.note_input(seat.latest_input, input_byte);
            }
            seat.latest_input = input_byte & 0x1F;
        }
    }

    /// Step one authoritative tick and return the encoded `ServerMsg::TickBroadcast` bytes.
    pub fn step_headless_tick(&mut self) -> Option<Vec<u8>> {
        let (_, _) = self.prepare_tick_and_dispatch()?;
        self.collect_subprocess_bots_sync();
        let (frame, _) = self.finish_tick_step()?;
        Some(ServerMsg::TickBroadcast(frame).encode())
    }

    fn lobby_seats(&self) -> Vec<LobbySeat> {
        self.seats.iter().map(SeatState::to_lobby_seat).collect()
    }

    fn host_slot(&self) -> Option<u8> {
        self.host_client_id
            .and_then(|cid| self.clients.get(&cid))
            .and_then(|c| c.slot)
    }

    fn remove_client_state(&mut self, client_id: u32) -> bool {
        let Some(client) = self.clients.remove(&client_id) else {
            return false;
        };

        let mut seat_changed = false;
        if let Some(slot) = client.slot {
            if let Some(seat) = self.seats.get_mut(slot as usize) {
                if seat.client_id == Some(client_id) {
                    if self.active_match.is_some() {
                        // Reserve exact slot & reconnect_token during active match; hold neutral input 0.
                        seat.connected = false;
                        seat.client_id = None;
                        seat.latest_input = 0;
                        seat.fire_edges = HumanFireEdges::default();
                        seat.latest_mouse_aim = None;
                        seat.pending_say = None;
                        if let Some(active) = &mut self.active_match {
                            let i = usize::from(slot);
                            active.pending_profile[i] = None;
                            active.pending_thought[i] = None;
                            // The seat is reserved: clear immediately, but a quick
                            // reclaim is still subject to its five-tick cooldown.
                            if let Some(ev) = active.display.submit(i, active.battle.tick(), "") {
                                active.recorder.record_display(&ev);
                                active.display_changes.push(ev);
                            }
                        }
                    } else {
                        seat.clear();
                    }
                    seat_changed = true;
                }
            }
        }

        let was_host = self.host_client_id == Some(client_id);
        if was_host {
            self.host_client_id = None;
            self.reassign_host_if_needed();
        }

        seat_changed || was_host
    }

    /// Evict clients whose outbound queue overflowed (`Full`) or closed (`Closed`), dropping
    /// their sender so the WS writer exits cleanly while preserving active match seats for
    /// token-based reconnect + full snapshot resync.
    fn evict_failed_clients(&mut self, mut failed: Vec<u32>) {
        while !failed.is_empty() {
            let mut lobby_changed = false;
            for cid in failed.drain(..) {
                if self.remove_client_state(cid) {
                    lobby_changed = true;
                }
            }
            if lobby_changed {
                self.sync_room_telemetry();
                if !self.clients.is_empty() {
                    let frame = OutboundFrame::from_msg(&ServerMsg::LobbyUpdate {
                        host_slot: self.host_slot(),
                        config: self.config,
                        seats: self.lobby_seats(),
                    });
                    for (&cid, client) in &self.clients {
                        if client.tx.try_send(frame.clone()).is_err() {
                            failed.push(cid);
                        }
                    }
                }
            }
        }
    }

    fn send_frame_to(&mut self, client_id: u32, frame: OutboundFrame) {
        let failed = if let Some(client) = self.clients.get(&client_id) {
            client.tx.try_send(frame).is_err()
        } else {
            false
        };
        if failed {
            self.evict_failed_clients(vec![client_id]);
        }
    }

    fn send_to(&mut self, client_id: u32, msg: &ServerMsg) {
        self.send_frame_to(client_id, OutboundFrame::from_msg(msg));
    }

    fn broadcast_frame(&mut self, frame: OutboundFrame) {
        let mut failed = Vec::new();
        for (&cid, client) in &self.clients {
            if client.tx.try_send(frame.clone()).is_err() {
                failed.push(cid);
            }
        }
        if !failed.is_empty() {
            self.evict_failed_clients(failed);
        }
    }

    #[cfg(test)]
    fn broadcast_msg(&mut self, msg: &ServerMsg) {
        if self.clients.is_empty() {
            return;
        }
        self.broadcast_frame(OutboundFrame::from_msg(msg));
    }

    fn broadcast_lobby_update(&mut self, exclude_client: Option<u32>) {
        self.sync_room_telemetry();
        self.sync_seat_portraits();
        if self.clients.is_empty() {
            return;
        }
        let frame = OutboundFrame::from_msg(&ServerMsg::LobbyUpdate {
            host_slot: self.host_slot(),
            config: self.config,
            seats: self.lobby_seats(),
        });
        let mut failed = Vec::new();
        for (&cid, client) in &self.clients {
            if Some(cid) != exclude_client && client.tx.try_send(frame.clone()).is_err() {
                failed.push(cid);
            }
        }
        if !failed.is_empty() {
            self.evict_failed_clients(failed);
        }
    }

    fn sync_room_telemetry(&self) {
        let Some(store) = &self.telemetry else {
            return;
        };
        let (in_match, round, tick, scores, tank_count, brawl_mode, team_2v2) =
            if let Some(active) = &self.active_match {
                (
                    true,
                    active.battle.round_number(),
                    active.battle.tick(),
                    active.battle.scores().to_vec(),
                    active.tank_count,
                    active.brawl_mode,
                    active.team_2v2,
                )
            } else {
                let occupied = self.seats.iter().filter(|s| s.occupied).count();
                (
                    false,
                    0,
                    0,
                    Vec::new(),
                    occupied,
                    self.config.brawl_mode,
                    self.config.team_2v2,
                )
            };

        let seats = self
            .seats
            .iter()
            .filter(|s| s.occupied)
            .map(|s| {
                let role = s.summary_role();
                LiveSeatStats {
                    slot: s.slot,
                    name: s.name.clone(),
                    role,
                    connected: s.connected,
                    score: scores.get(s.slot as usize).copied().unwrap_or(0),
                }
            })
            .collect();

        store.update_room(LiveRoomStats {
            room_id: self.room_id.clone(),
            in_match,
            brawl_mode,
            team_2v2,
            tank_count,
            human_clients: self.clients.len(),
            round,
            tick,
            seats,
            updated_at_ms: now_unix_ms(),
        });
    }

    fn sanitize_name(raw: String, fallback: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            fallback.to_string()
        } else {
            trimmed.chars().take(32).collect()
        }
    }

    fn reassign_host_if_needed(&mut self) {
        let host_valid = self
            .host_client_id
            .and_then(|cid| self.clients.get(&cid))
            .and_then(|c| c.slot)
            .is_some();
        if host_valid {
            return;
        }
        self.host_client_id = self
            .seats
            .iter()
            .find(|s| {
                s.occupied
                    && s.connected
                    && s.client_id.is_some()
                    && matches!(s.role, SeatRole::Human | SeatRole::BotBridge)
            })
            .and_then(|s| s.client_id);
    }

    fn broadcast_snapshots(&mut self) {
        let Some(active) = self.active_match.as_ref() else { return };
        if !active.display.snapshot(active.battle.tick()).iter()
            .any(|e| matches!(e, tank_core::DisplayEvent::Thought { .. })) {
            self.broadcast_frame(active.encode_snapshot_frame());
            return;
        }
        let failed = self.clients.iter().filter_map(|(&id, client)| {
            client.tx.try_send(active.snapshot_for(Some(client))).is_err().then_some(id)
        }).collect::<Vec<_>>();
        if !failed.is_empty() { self.evict_failed_clients(failed); }
    }

    fn send_requested_snapshot(&mut self, client_id: u32) {
        let Some(client) = self.clients.get_mut(&client_id) else {return};
        let now=std::time::Instant::now();
        if client.next_snapshot.is_some_and(|t| now < t) { return; }
        if let Some(active)=&self.active_match {
            client.next_snapshot=Some(now + Duration::from_millis(500));
            let frame=active.snapshot_for(Some(client)); self.send_frame_to(client_id,frame);
        }
    }

    fn handle_join(
        &mut self,
        client_id: u32,
        player_name: String,
        role: SeatRole,
        reconnect_token: Option<u128>,
        fallback_token: u128,
        tx: mpsc::Sender<OutboundFrame>,
    ) {
        if role == SeatRole::ServerLaika {
            let _ = tx.try_send(OutboundFrame::from_msg(&ServerMsg::Error {
                code: 400,
                message: "ServerLaika seats are managed by the server".to_string(),
            }));
            return;
        }

        let formal_spectator = role == SeatRole::Spectator && !reconnect_token.is_some_and(|tok|
            self.seats.iter().any(|s| s.occupied && s.reconnect_token == Some(tok)));
        // Active match path: reconnect seat reclaiming OR mid-match late-join spectator.
        if self.active_match.is_some() {
            if let Some(tok) = reconnect_token {
                if let Some(slot_idx) = self.seats.iter().position(|s| {
                    s.occupied && !s.connected && s.client_id.is_none() && s.role == role
                        && s.reconnect_token == Some(tok)
                        && matches!(s.role, SeatRole::Human | SeatRole::BotBridge)
                }) {
                    let old_cid = self.seats[slot_idx].client_id;
                    if let Some(old) = old_cid {
                        self.clients.remove(&old);
                        if self.host_client_id == Some(old) {
                            self.host_client_id = Some(client_id);
                        }
                    }

                    let seat = &mut self.seats[slot_idx];
                    seat.connected = true;
                    seat.client_id = Some(client_id);
                    let slot = seat.slot;

                    self.clients.insert(
                        client_id,
                        ConnectedClient { formal_spectator: false, next_snapshot: None, slot: Some(slot), portraits: false, portrait_changed_at: None,
                            tx,
                        },
                    );
                    if self.host_client_id.is_none() {
                        self.host_client_id = Some(client_id);
                    }
                    self.idle_match_ticks = 0;

                    let is_host = self.host_client_id == Some(client_id);
                    let welcome = ServerMsg::Welcome {
                        client_id,
                        reconnect_token: tok,
                        your_slot: Some(slot),
                        is_host,
                        room_id: self.room_id.clone(),
                        config: self.config,
                        seats: self.lobby_seats(),
                    };
                    self.send_to(client_id, &welcome);

                    if let Some(active) = &self.active_match {
                        let start_msg = ServerMsg::MatchStart(active.match_start_info(Some(slot)));
                        let snap_frame = active.snapshot_for(self.clients.get(&client_id));
                        self.send_to(client_id, &start_msg);
                        self.send_frame_to(client_id, snap_frame);
                    }

                    self.broadcast_lobby_update(Some(client_id));
                    return;
                }
            }

            // Mid-match late-join spectator.
            self.clients
                .insert(client_id, ConnectedClient { formal_spectator, next_snapshot: None, slot: None, tx, portraits: false, portrait_changed_at: None });
            self.idle_match_ticks = 0;

            let welcome = ServerMsg::Welcome {
                client_id,
                reconnect_token: fallback_token,
                your_slot: None,
                is_host: false,
                room_id: self.room_id.clone(),
                config: self.config,
                seats: self.lobby_seats(),
            };
            self.send_to(client_id, &welcome);

            if let Some(active) = &self.active_match {
                let start_msg = ServerMsg::MatchStart(active.match_start_info(None));
                let snap_frame = active.snapshot_for(self.clients.get(&client_id));
                self.send_to(client_id, &start_msg);
                self.send_frame_to(client_id, snap_frame);
            }
            return;
        }

        // Lobby join path.
        let mut assigned_slot: Option<u8> = None;
        if matches!(role, SeatRole::Human | SeatRole::BotBridge) {
            if let Some(seat) = self.seats.iter_mut().find(|s| !s.occupied) {
                let fallback = format!("P{}", seat.slot + 1);
                seat.occupied = true;
                seat.connected = true;
                seat.role = role;
                seat.ready = false;
                seat.name = Self::sanitize_name(player_name, &fallback);
                seat.client_id = Some(client_id);
                seat.reconnect_token = Some(fallback_token);
                seat.latest_input = 0;
                seat.fire_edges = HumanFireEdges::default();
                seat.latest_mouse_aim = None;
                seat.pending_say = None;
                seat.bot_kind = None;
                assigned_slot = Some(seat.slot);
            }
        }

        self.clients.insert(
            client_id,
            ConnectedClient { formal_spectator, next_snapshot: None, slot: assigned_slot, portraits: false, portrait_changed_at: None,
                tx,
            },
        );
        if assigned_slot.is_some() && self.host_client_id.is_none() {
            self.host_client_id = Some(client_id);
        }

        let is_host = self.host_client_id == Some(client_id);
        let welcome = ServerMsg::Welcome {
            client_id,
            reconnect_token: fallback_token,
            your_slot: assigned_slot,
            is_host,
            room_id: self.room_id.clone(),
            config: self.config,
            seats: self.lobby_seats(),
        };
        self.send_to(client_id, &welcome);
        if assigned_slot.is_some() {
            self.broadcast_lobby_update(Some(client_id));
        }
    }

    fn handle_disconnect(&mut self, client_id: u32) -> bool {
        let lobby_changed = self.remove_client_state(client_id);
        if lobby_changed && !self.clients.is_empty() {
            self.broadcast_lobby_update(None);
        }

        self.should_keep_alive()
    }

    fn should_keep_alive(&self) -> bool {
        if !self.clients.is_empty() {
            return true;
        }
        if self.active_match.is_some() {
            let max_idle_ticks = EMPTY_MATCH_IDLE_SECS * u64::from(self.tick_hz);
            return self.idle_match_ticks < max_idle_ticks;
        }
        false
    }

    #[cfg(test)]
    fn handle_client_message(&mut self, client_id: u32, msg: ClientMsg) {
        self.handle_client_message_ext(client_id, msg, None, None, vec![]);
    }

    fn handle_client_message_ext(
        &mut self,
        client_id: u32,
        msg: ClientMsg,
        mouse_aim: Option<MouseAimInput>,
        say: Option<String>,
        display: Vec<tank_core::DisplayEvent>,
    ) {
        if !self.clients.contains_key(&client_id) {
            return;
        }

        match msg {
            ClientMsg::Ping { client_time_ms } => {
                self.send_to(
                    client_id,
                    &ServerMsg::Pong {
                        client_time_ms,
                        server_tick: self.current_tick(),
                    },
                );
            }
            ClientMsg::SetReady { ready } => {
                if self.active_match.is_some() {
                    return;
                }
                if let Some(slot) = self.clients.get(&client_id).and_then(|c| c.slot) {
                    if let Some(seat) = self.seats.get_mut(slot as usize) {
                        seat.ready = ready;
                        self.broadcast_lobby_update(None);
                    }
                }
            }
            ClientMsg::HostCommand(action) => {
                if self.host_client_id != Some(client_id) {
                    self.send_to(
                        client_id,
                        &ServerMsg::Error {
                            code: 403,
                            message: "only room host can execute host commands".to_string(),
                        },
                    );
                    return;
                }
                self.handle_host_action(client_id, action);
            }
            ClientMsg::ResetHumanInput { .. } => {
                if let Some(seat) = self
                    .clients
                    .get(&client_id)
                    .and_then(|c| c.slot)
                    .and_then(|slot| self.seats.get_mut(usize::from(slot)))
                    .filter(|seat| seat.role == SeatRole::Human)
                {
                    seat.latest_input = 0;
                    seat.fire_edges = HumanFireEdges::default();
                    seat.latest_mouse_aim = None;
                }
            }
            ClientMsg::InputTick {
                tick,
                input_byte,
                client_checksum,
            } => {
                if let Some(slot) = self.clients.get(&client_id).and_then(|c| c.slot) {
                    if let Some(seat) = self.seats.get_mut(slot as usize) {
                        if seat.role == SeatRole::Human {
                            seat.fire_edges.note_input(seat.latest_input, input_byte);
                            seat.latest_mouse_aim = mouse_aim;
                        } else {
                            seat.latest_mouse_aim = None;
                        }
                        seat.latest_input = input_byte & 0x1F;
                        if let Some(active) = self.active_match.as_mut().filter(|a| {
                            seat.role == SeatRole::BotBridge && tick >= a.round_start_tick && tick <= a.battle.tick()
                        }) {
                            let i = usize::from(slot);
                            // Reject claimed slot/TTL. A seat can only update itself, never a teammate.
                            if let Some(clean) = say.as_deref().and_then(tank_core::sanitize_team_msg) {
                                seat.pending_say = Some(clean);
                            }
                            for event in display {
                                match event {
                                    tank_core::DisplayEvent::Profile { info, .. } => active.pending_profile[i] = Some(PendingProfile::Register(info)),
                                    tank_core::DisplayEvent::Thought { text, .. } => active.pending_thought[i] = Some(text),
                                }
                            }
                        }
                    }
                }
                if let (Some(client_sum), Some(active)) = (client_checksum, &self.active_match) {
                    if let Some(server_sum) = active.lookup_checksum(tick) {
                        if server_sum != client_sum {
                            self.send_requested_snapshot(client_id);
                        }
                    }
                }
            }
            ClientMsg::RequestSnapshot { from_tick: _ } => {
                if self.active_match.is_some() {
                    self.send_requested_snapshot(client_id);
                } else {
                    self.send_to(
                        client_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "no active match for snapshot".to_string(),
                        },
                    );
                }
            }
            ClientMsg::JoinRoom { .. } => {
                self.send_to(
                    client_id,
                    &ServerMsg::Error {
                        code: 400,
                        message: "already joined a room".to_string(),
                    },
                );
            }
            ClientMsg::SetPortrait { bytes } => self.handle_set_portrait(client_id, None, bytes),
            ClientMsg::SetSeatPortrait { slot, bytes } => self.handle_set_portrait(client_id, Some(slot), bytes),
        }
    }

    /// Stores a seat's portrait and passes it to everyone in the room who can show it.
    /// `target` None is the sender's own seat (a person, or a bridged bot); `Some(slot)`
    /// may also name a server bot's seat when the sender is the host. The first message
    /// from a client, even an empty or refused one, also sends it every portrait already
    /// in the room.
    fn handle_set_portrait(&mut self, client_id: u32, target: Option<u8>, bytes: Vec<u8>) {
        let Some(client) = self.clients.get_mut(&client_id) else {
            return;
        };
        let first = !client.portraits;
        client.portraits = true;
        let own = client.slot;
        let last_change = client.portrait_changed_at;
        if first {
            let existing: Vec<(u8, Arc<Vec<u8>>)> = self
                .seats
                .iter()
                .filter(|seat| seat.occupied && (Some(seat.slot) != own || target.is_some()))
                .filter_map(|seat| seat.portrait.clone().map(|p| (seat.slot, p)))
                .collect();
            for (s, p) in existing {
                self.send_to(client_id, &ServerMsg::Portrait { slot: s, bytes: p.to_vec() });
            }
        }
        let is_host = self.host_client_id == Some(client_id);
        let allowed = |seat: &SeatState| {
            seat.occupied
                && if seat.client_id == Some(client_id) {
                    matches!(seat.role, SeatRole::Human | SeatRole::BotBridge)
                } else {
                    is_host && seat.is_server_bot()
                }
        };
        let Some(slot) = target.or(own).filter(|&s| self.seats.get(usize::from(s)).is_some_and(allowed)) else {
            if target.is_some() {
                self.send_to(
                    client_id,
                    &ServerMsg::Error { code: 403, message: "only your own seat, or a server bot's seat for the host, takes a portrait".to_string() },
                );
            }
            return;
        };
        if !bytes.is_empty() && !portrait_bytes_ok(&bytes) {
            self.send_to(
                client_id,
                &ServerMsg::Error {
                    code: 400,
                    message: "portrait must be a JPEG, PNG or WebP of at most 32 KiB, or an animated TTAP of at most 60 KiB, \
                              holding a picture of at most 4096 pixels a side and 2048 x 2048 pixels in all"
                        .to_string(),
                },
            );
            return;
        }
        let i = usize::from(slot);
        let same = match (&self.seats[i].portrait, bytes.is_empty()) {
            (None, true) => true,
            (Some(old), false) => old.as_slice() == bytes.as_slice(),
            _ => false,
        };
        if same {
            if !bytes.is_empty() {
                // A reconnecting client re-sends its picture: show it again to itself only.
                self.send_to(client_id, &ServerMsg::Portrait { slot, bytes });
            }
            return;
        }
        let now = Instant::now();
        if last_change.is_some_and(|t| now.duration_since(t) < PORTRAIT_MIN_INTERVAL) {
            self.send_to(
                client_id,
                &ServerMsg::Error { code: 429, message: "portrait changed too often, try again in a moment".to_string() },
            );
            return;
        }
        if let Some(c) = self.clients.get_mut(&client_id) {
            c.portrait_changed_at = Some(now);
        }
        self.seats[i].portrait = (!bytes.is_empty()).then(|| Arc::new(bytes.clone()));
        self.portrait_shown[i] = self.seats[i].portrait.clone();
        self.broadcast_portrait(slot, bytes);
    }

    /// Copies the seats' pictures into the running match, for its replays.
    fn refresh_match_portraits(&mut self) {
        let portraits: Vec<(u8, Arc<Vec<u8>>)> = self
            .seats
            .iter()
            .filter(|s| s.occupied)
            .filter_map(|s| s.portrait.clone().map(|p| (s.slot, p)))
            .collect();
        if let Some(active) = self.active_match.as_mut() {
            active.replay_portraits = portraits;
        }
    }

    fn broadcast_portrait(&mut self, slot: u8, bytes: Vec<u8>) {
        self.refresh_match_portraits();
        let frame = OutboundFrame::from_msg(&ServerMsg::Portrait { slot, bytes });
        let mut failed = Vec::new();
        for (&cid, client) in &self.clients {
            if client.portraits && client.tx.try_send(frame.clone()).is_err() {
                failed.push(cid);
            }
        }
        if !failed.is_empty() {
            self.evict_failed_clients(failed);
        }
    }

    /// Tells clients about every seat whose picture changed since they were last told:
    /// a seat that was emptied, or seats that were packed into new slots.
    fn sync_seat_portraits(&mut self) {
        for i in 0..self.portrait_shown.len() {
            let now = self.seats.get(i).and_then(|s| s.portrait.clone());
            let same = match (&self.portrait_shown[i], &now) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            if !same {
                self.portrait_shown[i] = now.clone();
                self.broadcast_portrait(i as u8, now.map(|p| p.to_vec()).unwrap_or_default());
            }
        }
    }

    fn handle_host_action(&mut self, host_id: u32, action: HostAction) {
        match action {
            HostAction::SetConfig(raw_cfg) => {
                if let Some(active)=self.active_match.as_mut() {
                    // Everything except the mode remains locked. Old additive-timer rooms
                    // must be restarted before opting in to the new rules.
                    let mut next=self.config;
                    next.mode=raw_cfg.mode;
                    if !active.brawl_mode && next==raw_cfg && next.mode != self.config.mode {
                        active.battle.queue_mode(next.mode,active.seed);
                        active.recorder.record_next_mode(next.mode,active.seed);
                        self.config=next;
                        self.broadcast_lobby_update(None);
                        self.broadcast_snapshots();
                        return;
                    }
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "cannot change config while match is active".to_string(),
                        },
                    );
                    return;
                }
                let crate_max = raw_cfg.crate_max.min(10);
                let sanitized_crate =
                    CrateSettings::new(usize::from(crate_max), raw_cfg.crate_interval_mult);
                let requested_max = if raw_cfg.team_2v2 {
                    raw_cfg.max_tanks.max(4)
                } else {
                    raw_cfg.max_tanks
                }
                .clamp(2, MAX_SERVER_ROOM_TANKS as u8);

                // Never evict an occupied external human/bot-bridge client seat when shrinking max_tanks.
                let min_required = self
                    .seats
                    .iter()
                    .filter(|s| {
                        s.occupied
                            && s.client_id.is_some()
                            && matches!(s.role, SeatRole::Human | SeatRole::BotBridge)
                    })
                    .map(|s| s.slot + 1)
                    .max()
                    .unwrap_or(2)
                    .max(2);
                let final_max = requested_max.max(min_required);

                self.config = RoomConfig {
                    max_tanks: final_max,
                    max_bullets: raw_cfg.max_bullets.min(10),
                    use_smooth_collision: raw_cfg.use_smooth_collision,
                    crate_max,
                    crate_interval_mult: sanitized_crate.spawn_interval_multiplier(),
                    mode: raw_cfg.mode,
                    spread_spawns: raw_cfg.spread_spawns,
                    brawl_mode: raw_cfg.brawl_mode,
                    large_maze: raw_cfg.large_maze,
                    team_2v2: raw_cfg.team_2v2,
                };

                let target_len = usize::from(self.config.max_tanks);
                if target_len > self.seats.len() {
                    for slot in self.seats.len()..target_len {
                        self.seats.push(SeatState::empty(slot as u8));
                    }
                } else if target_len < self.seats.len() {
                    self.seats.truncate(target_len);
                }

                self.broadcast_lobby_update(None);
            }
            HostAction::AddLaika => {
                if self.active_match.is_some() {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "cannot add Laika while match is active".to_string(),
                        },
                    );
                    return;
                }
                if !self.add_laika_seat() {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "room is full".to_string(),
                        },
                    );
                    return;
                }
                self.broadcast_lobby_update(None);
            }
            HostAction::AddBot { bot_kind } => {
                if self.active_match.is_some() {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "cannot add bot while match is active".to_string(),
                        },
                    );
                    return;
                }
                let Some(spec) = bots::resolve_bot_spec(&self.repo_root, bot_kind) else {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 400,
                            message: format!("unknown bot_kind: {bot_kind}"),
                        },
                    );
                    return;
                };
                if !self.add_bot_seat(&spec) {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "room is full".to_string(),
                        },
                    );
                    return;
                }
                self.broadcast_lobby_update(None);
            }
            HostAction::RemoveLaika => {
                if self.active_match.is_some() {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "cannot remove Laika while match is active".to_string(),
                        },
                    );
                    return;
                }
                if let Some(seat) = self
                    .seats
                    .iter_mut()
                    .rev()
                    .find(|s| s.is_server_bot())
                {
                    seat.clear();
                    self.broadcast_lobby_update(None);
                } else {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 404,
                            message: "no server bot seat to remove".to_string(),
                        },
                    );
                }
            }
            HostAction::StartMatch { seed } => {
                if self.active_match.is_some() {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "match already active".to_string(),
                        },
                    );
                    return;
                }
                self.execute_start_match(host_id, seed);
            }
            HostAction::StartMatchChecked {
                seed,
                expected_len,
                expected_seats,
            } => {
                if self.active_match.is_some() {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "match already active".to_string(),
                        },
                    );
                    return;
                }
                let expected_n = usize::from(expected_len);
                let actual = self.collect_expected_seats();
                if expected_n > MAX_PLAYERS
                    || actual.len() != expected_n
                    || actual.as_slice() != &expected_seats[..expected_n]
                {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "房间座位或队伍已变化，已取消开局，请确认后重试".to_string(),
                        },
                    );
                    return;
                }
                self.execute_start_match(host_id, seed);
            }
            HostAction::RestartRound => {
                let Some(active) = &mut self.active_match else {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "no active match to restart".to_string(),
                        },
                    );
                    return;
                };
                if let Some(write)=active.prepare_replay_save(25,"_restart") { background_io(move || { write(); }); }
                if let Err(err) = active.battle.restart_round() {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 500,
                            message: format!("restart round failed: {err}"),
                        },
                    );
                    return;
                }
                for (slot, bot_opt) in active.server_bots.iter_mut().enumerate() {
                    if let Some(ServerBot::Laika(bot)) = bot_opt {
                        *bot = LaikaBot::new(slot, active.options.battle)
                            .with_round_start_seed(active.seed);
                    }
                }
                if active.brawl_mode {
                    active.apply_brawl_loadout();
                }
                active.segmented = false;
                active.recorder = RoundRecorder::start(
                    &active.battle,
                    active.seed,
                    active.fixed_maze,
                    active.seat_names.clone(),
                );
                active.last_say_tick = [None; MAX_TANKS];
                active.last_step_team_msgs.clear();
                active.pending_thought.fill(None);
                active.display.clear_round();
                active.display_changes.clear();
                for seat in &mut self.seats { seat.pending_say = None; }
                active.recorder.record_display_anchor(&active.display, active.battle.tick());
                for bot in active.server_bots.iter_mut().flatten() {
                    if let ServerBot::Subprocess(sub) = bot {
                        sub.reset_comms();
                    }
                }
                active.round_kills.clear();
                let tick = active.battle.tick();
                active.round_start_tick = tick;
                let checksum = active.battle.state_checksum();
                active.checksum_ring.clear();
                active.record_checksum(tick, checksum);
                if active.has_server_bots {
                    active.battle.snapshot_into(&mut active.snapshot);
                }
                let snap_frame = active.encode_snapshot_frame();
                self.broadcast_frame(snap_frame);
            }
            HostAction::SetTeams { len, teams } => {
                if self.active_match.is_some() {
                    self.send_to(
                        host_id,
                        &ServerMsg::Error {
                            code: 409,
                            message: "cannot change teams while match is active".to_string(),
                        },
                    );
                    return;
                }
                let n = usize::from(len).min(MAX_SERVER_ROOM_TANKS);
                if n == 0 {
                    for seat in &mut self.seats {
                        seat.team = None;
                    }
                } else {
                    let mut occupied_idx = 0usize;
                    for seat in &mut self.seats {
                        if seat.occupied {
                            seat.team = if occupied_idx < n && teams[occupied_idx] != 255 {
                                Some(teams[occupied_idx])
                            } else {
                                None
                            };
                            occupied_idx += 1;
                        } else {
                            seat.team = None;
                        }
                    }
                }
                self.broadcast_lobby_update(None);
            }
        }
    }

    fn collect_expected_seats(&self) -> Vec<ExpectedSeatSpec> {
        let mut actual: Vec<ExpectedSeatSpec> = self
            .seats
            .iter()
            .filter(|seat| {
                seat.occupied
                    && seat.role != SeatRole::Spectator
                    && usize::from(seat.slot) < MAX_PLAYERS
            })
            .map(|seat| ExpectedSeatSpec {
                slot: seat.slot,
                role: seat.role,
                team: seat.team,
            })
            .collect();
        actual.sort_by_key(|s| s.slot);
        actual
    }

    fn execute_start_match(&mut self, host_id: u32, seed: Option<u64>) {
        // Auto-fill ServerLaika seats when solo (to 2) or 2v2 mode (to 4) so play starts immediately.
        let occupied_count = self.seats.iter().filter(|s| s.occupied).count();
        let mut lobby_dirty = false;
        let has_explicit_teams = self.seats.iter().any(|s| s.occupied && s.team.is_some());
        if self.config.team_2v2 && !has_explicit_teams {
            while self.seats.iter().filter(|s| s.occupied).count() < 4 && self.add_laika_seat() {
                lobby_dirty = true;
            }
        } else if occupied_count == 1 && self.add_laika_seat() {
            lobby_dirty = true;
        }
        if self.compact_occupied_seats() {
            lobby_dirty = true;
        }
        if lobby_dirty {
            self.broadcast_lobby_update(None);
        }

        if let Err(err) = self.start_match_inner(seed) {
            self.send_to(
                host_id,
                &ServerMsg::Error {
                    code: 400,
                    message: err,
                },
            );
            return;
        }

        // Send personalized MatchStart (with each client's exact your_slot) to every connected client.
        let mut failed = Vec::new();
        let brawl_snap = if let Some(active) = &self.active_match {
            for (&cid, client) in &self.clients {
                let msg = ServerMsg::MatchStart(active.match_start_info(client.slot));
                if client.tx.try_send(OutboundFrame::from_msg(&msg)).is_err() {
                    failed.push(cid);
                }
            }
            if active.brawl_mode || active.battle.mode()!=tank_core::MatchMode::Classic || active.battle.custom_teams().is_some() {
                Some(active.encode_snapshot_frame())
            } else {
                None
            }
        } else {
            None
        };
        if !failed.is_empty() {
            self.evict_failed_clients(failed);
        }
        if let Some(snap) = brawl_snap {
            self.broadcast_frame(snap);
        }
    }

    fn add_laika_seat(&mut self) -> bool {
        let mut next_num = 1u32;
        while self
            .seats
            .iter()
            .any(|s| s.occupied && s.name == format!("Laika-{next_num}"))
        {
            next_num += 1;
        }
        let Some(seat) = self.seats.iter_mut().find(|s| !s.occupied) else {
            return false;
        };
        seat.occupied = true;
        seat.connected = true;
        seat.role = SeatRole::ServerLaika;
        seat.ready = true;
        seat.name = format!("Laika-{next_num}");
        seat.client_id = None;
        seat.reconnect_token = None;
        seat.latest_input = 0;
        seat.fire_edges = HumanFireEdges::default();
        seat.bot_kind = Some(0);
        true
    }

    fn unique_bot_name(&self, base: &str) -> String {
        if !self.seats.iter().any(|s| s.occupied && s.name == base) {
            return base.to_string();
        }
        let mut num = 2u32;
        loop {
            let candidate = format!("{base}-{num}");
            if !self
                .seats
                .iter()
                .any(|s| s.occupied && s.name == candidate)
            {
                return candidate;
            }
            num += 1;
        }
    }

    fn add_bot_seat(&mut self, entry: &bots::ResolvedBotSpec) -> bool {
        let name = self.unique_bot_name(&entry.name);
        let Some(seat) = self.seats.iter_mut().find(|s| !s.occupied) else {
            return false;
        };
        seat.occupied = true;
        seat.connected = true;
        seat.role = if entry.kind == 0 {
            SeatRole::ServerLaika
        } else {
            SeatRole::BotBridge
        };
        seat.ready = true;
        seat.name = name;
        seat.client_id = None;
        seat.reconnect_token = None;
        seat.latest_input = 0;
        seat.fire_edges = HumanFireEdges::default();
        seat.bot_kind = Some(entry.kind);
        true
    }

    /// Pack occupied seats into contiguous slots `0..occupied_count` so every slot index
    /// maps 1:1 to `Battle::tanks()[slot]`. Returns `true` if any seat moved.
    fn compact_occupied_seats(&mut self) -> bool {
        let mut write_idx = 0usize;
        let mut moved = false;
        for read_idx in 0..self.seats.len() {
            if self.seats[read_idx].occupied {
                if read_idx != write_idx {
                    self.seats.swap(read_idx, write_idx);
                    self.seats[write_idx].slot = write_idx as u8;
                    self.seats[read_idx].slot = read_idx as u8;
                    if let Some(cid) = self.seats[write_idx].client_id {
                        if let Some(client) = self.clients.get_mut(&cid) {
                            client.slot = Some(write_idx as u8);
                        }
                    }
                    moved = true;
                }
                write_idx += 1;
            }
        }
        moved
    }

    fn generate_seed(&self) -> u64 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(4399, |d| d.as_nanos() as u64);
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for &b in self.room_id.as_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        mix64(nanos ^ hash)
    }

    fn start_match_inner(&mut self, seed: Option<u64>) -> Result<(), String> {
        let tank_count = self.seats.iter().filter(|s| s.occupied).count();
        if !(2..=MAX_SERVER_ROOM_TANKS).contains(&tank_count) {
            return Err(format!(
                "match requires 2..={MAX_SERVER_ROOM_TANKS} occupied seats, got {tank_count}"
            ));
        }

        let actual_seed = seed.unwrap_or_else(|| self.generate_seed());
        let options = self.config.to_battle_options();
        let has_explicit_teams = self.seats[..tank_count].iter().any(|s| s.team.is_some());
        let resolved_custom_teams: Option<Vec<u8>> = if has_explicit_teams {
            let mut used = [false; 256];
            for seat in &self.seats[..tank_count] {
                if let Some(t) = seat.team {
                    used[usize::from(t)] = true;
                }
            }
            let mut next_solo = 0u8;
            let mut teams_vec = Vec::with_capacity(tank_count);
            for seat in &self.seats[..tank_count] {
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
            if distinct.len() < 2 {
                return Err(
                    "至少需要 2 个不同阵营才能开局（请调整座位队伍或清空队伍）".to_string()
                );
            }
            if distinct.len() == tank_count {
                None
            } else {
                Some(teams_vec)
            }
        } else {
            None
        };

        // T12 builders send an independent spread flag. Use the *resolved*
        // formation, not the legacy shortcut, and keep map size independent.
        // Pre-T12 clients cannot set this flag; retain their exact layout policy.
        let builder_teams = self.config.spread_spawns && has_explicit_teams;
        let legacy_2v2 = self.config.team_2v2 && !builder_teams;
        let use_large_maze = MazeOptions::uses_large(tank_count, self.config.large_maze || legacy_2v2);
        let fixed_maze = MazeOptions::resolve(tank_count, self.config.large_maze || legacy_2v2);
        let spread_spawns = self.config.spread_spawns || use_large_maze;
        let team_2v2 = (legacy_2v2 && tank_count == 4 && !has_explicit_teams)
            || (builder_teams && matches!(resolved_custom_teams.as_deref(), Some([0, 0, 1, 1])));
        let brawl_mode = self.config.brawl_mode;
        let mut battle = Battle::new_configured_round(
            tank_count,
            options,
            fixed_maze,
            actual_seed,
            spread_spawns,
            team_2v2,
        )
        .map_err(|e| format!("failed to create battle: {e}"))?;
        if let Some(ref teams) = resolved_custom_teams {
            battle.set_custom_teams(teams)?;
        }

        let mut seat_names = Vec::with_capacity(tank_count);
        let mut display = tank_core::DisplayBoard::default();
        let mut server_bots = Vec::with_capacity(tank_count);
        let mut has_server_bots = false;
        let mut has_laika = false;
        let repo_root = self.repo_root.clone();
        for slot in 0..tank_count {
            let seat = &mut self.seats[slot];
            seat.latest_input = 0;
            seat.fire_edges = HumanFireEdges::default();
            seat.latest_mouse_aim = None;
            seat.pending_say = None;
            seat_names.push(seat.name.clone());
            if let Some(bot_kind) = seat.bot_kind {
                has_server_bots = true;
                let bot = spawn_server_bot(
                    &repo_root,
                    bot_kind,
                    slot,
                    options.battle,
                    actual_seed,
                );
                let actual_kind = if matches!(bot, ServerBot::Laika(_)) {
                    has_laika = true;
                    0
                } else { bot_kind };
                if let Some(info) = bot_profile(&repo_root, actual_kind) {
                    display.register(slot, info);
                }
                server_bots.push(Some(bot));
            } else {
                server_bots.push(None);
            }
        }

        battle.start_mode(self.config.mode,actual_seed,0);

        let snapshot = battle.snapshot();
        let initial_checksum = battle.state_checksum();
        let mut checksum_ring = VecDeque::with_capacity(CHECKSUM_RING_CAPACITY);
        checksum_ring.push_back((battle.tick(), initial_checksum));

        let initial_scores = battle.scores().to_vec();
        let start_tick = battle.tick();
        let mut recorder =
            RoundRecorder::start(&battle, actual_seed, fixed_maze, seat_names.clone());
        recorder.record_display_anchor(&display, start_tick);

        self.active_match = Some(ActiveMatch {
            room_id: self.room_id.clone(),
            repo_root: self.repo_root.clone(),
            auto_record: self.auto_record,
            seed: actual_seed,
            tank_count,
            fixed_maze,
            options,
            seat_names,
            seat_roles: self.seats[..tank_count].iter().map(SeatState::summary_role).collect(),
            seat_teams: (0..tank_count).map(|i| battle.team_of(i)).collect(),
            segmented: false,
            #[cfg(test)]
            segment_ticks: None,
            brawl_mode,
            spread_spawns,
            team_2v2,
            next_brawl_crate_tick: None,
            round_start_tick: start_tick,
            prev_scores: initial_scores,
            battle,
            recorder,
            round_kills: Vec::new(),
            snapshot,
            world_threats: WorldThreats::new(),
            server_bots,
            has_server_bots,
            has_laika,
            hits_buf: Vec::with_capacity(tank_count),
            inputs_buf: vec![TankInput::default(); tank_count],
            input_bytes_buf: vec![0u8; tank_count],
            mouse_aims_buf: vec![None; tank_count],
            display_changes: display.snapshot(start_tick),
            display,
            pending_profile: std::array::from_fn(|_|None),
            pending_thought: std::array::from_fn(|_|None),
            last_say_tick: [None; MAX_TANKS],
            last_step_team_msgs: Vec::new(),
            checksum_ring,
            replay_portraits: Vec::new(),
        });
        self.refresh_match_portraits();
        self.idle_match_ticks = 0;
        self.sync_room_telemetry();
        Ok(())
    }

    #[allow(clippy::needless_range_loop)]
    fn prepare_tick_and_dispatch(&mut self) -> Option<(u64, [bool; MAX_TANKS])> {
        let active = self.active_match.as_mut()?;
        let tank_count = active.tank_count;

        if active.has_server_bots {
            active.battle.snapshot_into(&mut active.snapshot);
        }

        let current_tick = active.battle.tick();
        let round_num = active.battle.round_number();
        let max_bullets = active.options.battle.max_bullets;
        let mut dispatched_slots = [false; MAX_TANKS];

        // Phase 1: Dispatch all alive subprocess bots concurrently so 7 Python bots in 8P Brawl
        // overlap in parallel instead of stacking sequentially on the room task.
        for slot in 0..tank_count {
            let needs_fallback = matches!(
                active.server_bots[slot].as_ref(),
                Some(ServerBot::Subprocess(sub)) if sub.is_dead()
            );
            if needs_fallback {
                eprintln!(
                    "[tank_server] subprocess bot on slot {slot} exited unexpectedly; falling back to LaikaBot"
                );
                let seed = mix64(active.seed ^ ((slot as u64 + 1) * 0x9e37_79b9));
                active.server_bots[slot] = Some(ServerBot::Laika(
                    LaikaBot::new(slot, active.options.battle).with_round_start_seed(seed),
                ));
                active.has_laika = true;
                // Keep the original seat label stable. Publish the new controller
                // on its first completed tick, preserving the previous replay frame.
                active.pending_profile[slot] = Some(PendingProfile::Takeover(
                    bot_profile(&active.repo_root, 0).expect("Laika is always built in"),
                ));
                active.pending_thought[slot] = None;
                self.seats[slot].pending_say = None;
                continue;
            }
            if let Some(ServerBot::Subprocess(sub)) = active.server_bots[slot].as_mut() {
                let is_alive = active.snapshot.tanks().get(slot).is_some_and(|t| t.alive);
                sub.drain_late_replies();
                if is_alive {
                    // Only this one observation gets N-1 messages. Never deliver stale traffic
                    // after an over-budget worker becomes available.
                    sub.inbox.clear();
                    let team = active.battle.team_of(slot);
                    for (sent_team, msg) in &active.last_step_team_msgs {
                        if Some(*sent_team) == team
                            && usize::from(msg.from) != slot
                            && sub.inbox.len() < 64
                        {
                            sub.inbox.push(TeamMessageObs {
                                from: usize::from(msg.from),
                                tick: msg.tick,
                                text: msg.text.clone(),
                            });
                        }
                    }
                    if sub.in_flight_tick.is_some() || sub.dead {
                        continue;
                    }
                    let obs = build_tick_observation_with_team_msgs(
                        &active.battle,
                        &active.snapshot,
                        slot,
                        Some(round_num),
                        max_bullets,
                        std::mem::take(&mut sub.inbox),
                    );
                    dispatched_slots[slot] = sub.dispatch(current_tick, obs);
                } else {
                    sub.reset_comms();
                }
            }
        }

        // Fair zero-cheat visibility for server-side Laika bots (filters cloaked mines with opacity <= 0).
        let visible_snapshot = if active.has_laika {
            let vis = active.snapshot.visible_for(None);
            active.world_threats.update(active.battle.maze(), &vis);
            Some(vis)
        } else {
            None
        };

        // Phase 2: Compute Rust Laika bots & human inputs while Python worker threads are running.
        for slot in 0..tank_count {
            let seat = &mut self.seats[slot];
            match active.server_bots[slot].as_mut() {
                Some(ServerBot::Laika(bot)) => {
                    let vis = visible_snapshot
                        .as_ref()
                        .expect("visible snapshot created when has_laika is true");
                    let is_alive = vis.tanks().get(slot).is_some_and(|t| t.alive);
                    let inp = if is_alive {
                        bot.decide_snapshot_with_threats(
                            active.battle.maze(),
                            vis,
                            &active.world_threats,
                        )
                    } else {
                        TankInput::default()
                    };
                    active.inputs_buf[slot] = inp;
                    active.input_bytes_buf[slot] = encode_input_byte(inp);
                    active.mouse_aims_buf[slot] = None;
                }
                Some(ServerBot::Subprocess(_)) => {
                    active.mouse_aims_buf[slot] = None;
                }
                None if seat.connected => {
                    let byte = if seat.role == SeatRole::Human {
                        seat.fire_edges.sample(seat.latest_input)
                    } else {
                        seat.latest_input & 0x1F
                    };
                    active.inputs_buf[slot] = decode_input_byte(byte);
                    active.input_bytes_buf[slot] = byte;
                    active.mouse_aims_buf[slot] = if seat.role == SeatRole::Human {
                        seat.latest_mouse_aim
                    } else {
                        None
                    };
                }
                None => {
                    active.inputs_buf[slot] = TankInput::default();
                    active.input_bytes_buf[slot] = 0u8;
                    active.mouse_aims_buf[slot] = None;
                }
            }
        }

        Some((current_tick, dispatched_slots))
    }

    fn collect_subprocess_bots_sync(&mut self) {
        let Some(active) = self.active_match.as_mut() else {
            return;
        };
        let tank_count = active.tank_count;
        for slot in 0..tank_count {
            if let Some(ServerBot::Subprocess(sub)) = active.server_bots[slot].as_mut() {
                sub.drain_late_replies();
                let is_alive = active.snapshot.tanks().get(slot).is_some_and(|t| t.alive);
                let inp = if is_alive {
                    sub.last_input
                } else {
                    TankInput::default()
                };
                active.pending_thought[slot] = sub.pending_reply_thought.take().filter(|_| is_alive);
                if let Some(say) = sub.pending_reply_say.take().filter(|_| is_alive) {
                    self.seats[slot].pending_say = tank_core::sanitize_team_msg(&say);
                }
                active.inputs_buf[slot] = inp;
                active.input_bytes_buf[slot] = encode_input_byte(inp);
            }
        }
    }

    #[allow(clippy::needless_range_loop)]
    async fn collect_subprocess_bots_async(
        &mut self,
        current_tick: u64,
        dispatched_slots: [bool; MAX_TANKS],
        deadline: Instant,
    ) {
        let Some(active) = self.active_match.as_mut() else {
            return;
        };
        let tank_count = active.tank_count;
        // Phase 3: Collect replies from subprocess bots asynchronously under one shared tick deadline
        // so the Tokio worker thread is yielded while Python processes compute.
        for slot in 0..tank_count {
            if let Some(ServerBot::Subprocess(sub)) = active.server_bots[slot].as_mut() {
                let is_alive = active.snapshot.tanks().get(slot).is_some_and(|t| t.alive);
                let inp = if !is_alive {
                    TankInput::default()
                } else if dispatched_slots[slot] {
                    sub.collect_until(current_tick, deadline).await
                } else {
                    sub.last_input
                };
                active.pending_thought[slot] = sub.pending_reply_thought.take().filter(|_| is_alive);
                if let Some(say) = sub.pending_reply_say.take().filter(|_| is_alive) {
                    self.seats[slot].pending_say = tank_core::sanitize_team_msg(&say);
                }
                active.inputs_buf[slot] = inp;
                active.input_bytes_buf[slot] = encode_input_byte(inp);
            }
        }
    }

    fn finish_tick_step(&mut self) -> Option<(TickFrame, bool)> {
        let active = self.active_match.as_mut()?;
        let tank_count = active.tank_count;
        let pre_tick = active.battle.tick();
        active.last_step_team_msgs.clear();
        for slot in 0..tank_count {
            let maybe_say = self.seats[slot].pending_say.take();
            if self.seats[slot].connected {
                if let (Some(text), Some(team_id)) = (maybe_say, active.battle.team_of(slot)) {
                    let cooldown_ok = active.last_say_tick[slot].is_none_or(|prev| {
                        pre_tick >= prev.saturating_add(tank_core::TEAM_MSG_COOLDOWN_TICKS)
                    });
                    if cooldown_ok {
                        active.last_say_tick[slot] = Some(pre_tick);
                        active.recorder.record_team_say(slot, &text);
                        active.last_step_team_msgs.push((
                            team_id,
                            NetTeamMsg {
                                from: slot as u8,
                                tick: pre_tick,
                                text,
                            },
                        ));
                    }
                }
            }
        }
        for slot in 0..tank_count {
            match active.mouse_aims_buf[slot] {
                Some(m) if m.mode == 1 => {
                    let p = Point::new(f64::from(m.x), f64::from(m.y));
                    active.battle.set_mouse_aim(slot, Some(p));
                    active.battle.set_remote_aim(slot, Some(p));
                    active.recorder.record_mouse_aim(slot, 1, m.x, m.y);
                }
                Some(m) if m.mode == 2 => {
                    let p = Point::new(f64::from(m.x), f64::from(m.y));
                    active.battle.set_mouse_aim(slot, None);
                    active.battle.set_remote_aim(slot, Some(p));
                    active.recorder.record_mouse_aim(slot, 2, m.x, m.y);
                }
                _ => {
                    active.battle.set_mouse_aim(slot, None);
                    active.battle.set_remote_aim(slot, None);
                    active.recorder.record_mouse_aim(slot, 0, 0.0, 0.0);
                }
            }
        }
        let prev_round = active.battle.round_number();
        let new_tick = active
            .battle
            .step_into(&active.inputs_buf, &mut active.hits_buf)
            .ok()?;
        active.recorder.record_tick_inputs(&active.input_bytes_buf);
        for i in 0..tank_count {
            let (profile, thought) = match active.pending_profile[i].take() {
                Some(PendingProfile::Takeover(info)) => {
                    // One authoritative change feeds live clients, future snapshots,
                    // the completed frame and the next replay segment/round anchor.
                    active.display_changes.retain(|event| event.slot() != i);
                    let change = tank_core::DisplayEvent::Profile { slot: i as u8, info };
                    active.display.apply(new_tick, &change);
                    (Some(change), active.display.clear(i))
                }
                incoming => {
                    let profile = match incoming {
                        Some(PendingProfile::Register(info)) => active.display.register(i, info),
                        _ => None,
                    };
                    let thought = active.pending_thought[i].take()
                        .and_then(|text| active.display.submit(i, new_tick, &text));
                    (profile, thought)
                }
            };
            for event in [profile,thought].into_iter().flatten() {
                active.recorder.record_display(&event);
                active.display_changes.push(event);
            }
        }

        for ev in active.battle.last_events() {
            if let SimEvent::Kill {
                owner,
                victim,
                weapon,
            } = *ev
            {
                let killer = active
                    .seat_names
                    .get(owner)
                    .cloned()
                    .unwrap_or_else(|| format!("P{}", owner + 1));
                let victim_name = active
                    .seat_names
                    .get(victim)
                    .cloned()
                    .unwrap_or_else(|| format!("P{}", victim + 1));
                active.round_kills.push(RoundKillSummary {
                    tick: new_tick.saturating_sub(active.round_start_tick),
                    killer,
                    victim: victim_name,
                    weapon: weapon.as_sdk_str(),
                });
            }
        }

        let mut broadcast_snapshot = false;
        let round_changed = active.battle.round_number() != prev_round;
        let mut round_record: Option<ServerRoundRecord> = None;
        let mut save=None;

        if round_changed {
            save = active.prepare_replay_save(1, "");
            let kills = std::mem::take(&mut active.round_kills);
            let new_scores = active.battle.scores().to_vec();
            let mut winner: Option<String> = None;
            for (idx, &sc) in new_scores.iter().enumerate() {
                let old = active.prev_scores.get(idx).copied().unwrap_or(0);
                if sc > old {
                    if let Some(name) = active.seat_names.get(idx) {
                        winner = Some(match winner {
                            None => name.clone(),
                            Some(prev) => format!("{prev} & {name}"),
                        });
                    }
                }
            }
            let players = (0..tank_count)
                .map(|i| RoundPlayerSummary {
                    name: active
                        .seat_names
                        .get(i)
                        .cloned()
                        .unwrap_or_else(|| format!("P{}", i + 1)),
                    score: new_scores.get(i).copied().unwrap_or(0),
                    is_bot: matches!(active.seat_roles[i], "bot" | "bot_bridge"),
                    role: active.seat_roles[i],
                    team: active.seat_teams[i],
                })
                .collect();
            let mode = if active.team_2v2 {
                "2v2".to_string()
            } else if active.seat_teams.iter().any(Option::is_some) {
                "custom_teams".to_string()
            } else if tank_count == 2 {
                "1v1".to_string()
            } else {
                format!("{tank_count}p_ffa")
            };
            round_record = Some(ServerRoundRecord {
                room_id: self.room_id.clone(),
                mode,
                brawl_mode: active.brawl_mode,
                team_2v2: active.team_2v2,
                round: prev_round,
                duration_ticks: new_tick.saturating_sub(active.round_start_tick),
                tank_count,
                winner,
                players,
                replay_file: None,
                kills,
            });
            active.prev_scores = new_scores;
            active.round_start_tick = new_tick;
        }

        if active.brawl_mode {
            if round_changed {
                active.apply_brawl_loadout();
                broadcast_snapshot = true;
            } else if tank_net::finish_brawl_tick(&mut active.battle, &mut active.next_brawl_crate_tick) {
                active.recorder.record_post_brawl_crate();
                broadcast_snapshot = true;
            }
        }

        // No team/aim/input or brawl action from this tick may cross the boundary.
        let segment_due = active.recorder.needs_segment();
        #[cfg(test)]
        let segment_due = segment_due || active.segment_ticks.is_some_and(|n| active.recorder.total_ticks() >= n);
        if !round_changed && segment_due {
            if let Some(write) = active.prepare_replay_save(1, "_part") {
                background_io(move || { write(); });
            }
            active.segmented = true;
            active.recorder = RoundRecorder::start(&active.battle, active.seed, active.fixed_maze, active.seat_names.clone());
            active.recorder.record_display_anchor(&active.display, new_tick);
        }

        if round_changed {
            active.segmented = false;
            active.last_say_tick = [None; MAX_TANKS];
            active.last_step_team_msgs.clear();
            active.pending_thought.fill(None);
            active.display.clear_round();
            active.display_changes = active.display.snapshot(new_tick);
            for bot in active.server_bots.iter_mut().flatten() {
                if let ServerBot::Subprocess(sub) = bot {
                    sub.reset_comms();
                }
            }
            active.recorder = RoundRecorder::start(
                &active.battle,
                active.seed,
                active.fixed_maze,
                active.seat_names.clone(),
            );
            active.recorder.record_display_anchor(&active.display, new_tick);
        }

        let checksum = active.battle.state_checksum();
        active.record_checksum(new_tick, checksum);
        let server_checksum =
            (!broadcast_snapshot && new_tick % CHECKSUM_INTERVAL_TICKS == 0).then_some(checksum);
        let frame = TickFrame {
            tick: new_tick,
            inputs: active.input_bytes_buf.clone(),
            server_checksum,
        };

        if let Some(mut rec)=round_record {
            let store=self.telemetry.clone();
            background_io(move || { rec.replay_file=save.and_then(|write|write()); if let Some(store)=store { store.record_server_round(rec); } });
        }
        if round_changed || new_tick % CHECKSUM_INTERVAL_TICKS == 0 {
            self.sync_room_telemetry();
        }

        Some((frame, broadcast_snapshot))
    }

    async fn compute_next_tick_frame_async(&mut self) -> Option<(TickFrame, bool)> {
        let deadline = Instant::now() + PARALLEL_BOT_TICK_DEADLINE;
        let (current_tick, dispatched_slots) = self.prepare_tick_and_dispatch()?;
        if dispatched_slots.iter().any(|&d| d) {
            self.collect_subprocess_bots_async(current_tick, dispatched_slots, deadline)
                .await;
        } else {
            self.collect_subprocess_bots_sync();
        }
        self.finish_tick_step()
    }

    async fn step_tick(&mut self) -> bool {
        if self.clients.is_empty() {
            self.idle_match_ticks = self.idle_match_ticks.saturating_add(1);
            if !self.should_keep_alive() {
                return false;
            }
        } else {
            self.idle_match_ticks = 0;
        }

        if let Some((frame, broadcast_snapshot)) = self.compute_next_tick_frame_async().await {
            if !self.clients.is_empty() {
                let has_team_msgs = self
                    .active_match
                    .as_ref()
                    .is_some_and(|active| !active.last_step_team_msgs.is_empty() || !active.display_changes.is_empty());
                if !has_team_msgs {
                    let bytes = self.active_match.as_ref().map_or_else(
                        || ServerMsg::TickBroadcast(frame.clone()).encode(),
                        |active| encode_tick_broadcast_with_mouse(&frame, &active.mouse_aims_buf),
                    );
                    self.broadcast_frame(OutboundFrame::from_raw(bytes));
                } else {
                    let mut failed = Vec::new();
                    if let Some(active) = self.active_match.as_ref() {
                        let mut filtered = Vec::new();
                        for (&cid, client) in &self.clients {
                            let client_team = client
                                .slot
                                .and_then(|s| active.battle.team_of(usize::from(s)));
                            filtered.clear();
                            for (msg_team, msg) in &active.last_step_team_msgs {
                                if client.formal_spectator || (Some(*msg_team) == client_team && Some(msg.from) != client.slot) {
                                    filtered.push(msg.clone());
                                }
                            }
                            let own = active.last_step_team_msgs.iter().find_map(|(team,msg)|
                                (Some(*team)==client_team && Some(msg.from)==client.slot).then_some(msg));
                            let visible: Vec<_> = active.display_changes.iter()
                                .filter(|event| active.visible_to(client, event)).cloned().collect();
                            let bytes = encode_tick_display(
                                &frame,
                                &active.mouse_aims_buf,
                                &filtered, own, &visible,
                            );
                            if client.tx.try_send(OutboundFrame::from_raw(bytes)).is_err() {
                                failed.push(cid);
                            }
                        }
                    }
                    if let Some(active) = &mut self.active_match { active.display_changes.clear(); }
                    if !failed.is_empty() {
                        self.evict_failed_clients(failed);
                    }
                }
            } else if let Some(active) = &mut self.active_match {
                active.display_changes.clear();
            }
            if broadcast_snapshot {
                self.broadcast_snapshots();
            }
        }
        true
    }

    pub(crate) fn handle_command(&mut self, cmd: RoomCommand) -> bool {
        match cmd {
            RoomCommand::Join {
                ack,
                client_id,
                player_name,
                role,
                reconnect_token,
                fallback_token,
                tx,
            } => {
                self.handle_join(
                    client_id,
                    player_name,
                    role,
                    reconnect_token,
                    fallback_token,
                    tx,
                );
                let _=ack.send(self.clients.contains_key(&client_id));
                self.should_keep_alive()
            }
            RoomCommand::ClientMessage {
                client_id,
                msg,
                mouse_aim,
                say,
                display,
            } => {
                self.handle_client_message_ext(client_id, msg, mouse_aim, say, display);
                self.should_keep_alive()
            }
            RoomCommand::Disconnect { client_id } => self.handle_disconnect(client_id),
        }
    }
}

fn spawn_server_bot(
    repo_root: &Path,
    bot_kind: u8,
    slot: usize,
    settings: tank_core::BattleSettings,
    actual_seed: u64,
) -> ServerBot {
    if bot_kind == 0 {
        return ServerBot::Laika(LaikaBot::new(slot, settings).with_round_start_seed(actual_seed));
    }
    let Some(spec) = bots::resolve_bot_spec(repo_root, bot_kind) else {
        eprintln!(
            "[tank_server] unknown bot_kind={bot_kind} for slot {slot}, falling back to LaikaBot"
        );
        return ServerBot::Laika(LaikaBot::new(slot, settings).with_round_start_seed(actual_seed));
    };
    match spec.execution {
        bots::BotExecution::Laika => {
            ServerBot::Laika(LaikaBot::new(slot, settings).with_round_start_seed(actual_seed))
        }
        bots::BotExecution::BuiltinPython {
            script_path,
            embedded_kind,
        } => {
            // Prefer on-disk script when running inside the repo (supports live iteration),
            // and seamlessly fall back to the compiled-in embedded bot when deployed standalone.
            if let Some(path) = script_path.filter(|p| p.is_file()) {
                let clean_path = bots::clean_path_for_command(&path);
                let cmd = format!("python \"{clean_path}\"");
                if let Ok(sub) = SubprocessBot::spawn(&cmd, SUBPROCESS_BOT_TIMEOUT) {
                    return ServerBot::Subprocess(AsyncServerBot::new(slot, sub));
                }
                let cmd3 = format!("python3 \"{clean_path}\"");
                if let Ok(sub) = SubprocessBot::spawn(&cmd3, SUBPROCESS_BOT_TIMEOUT) {
                    return ServerBot::Subprocess(AsyncServerBot::new(slot, sub));
                }
            }
            if let Some(embedded) =
                tank_arena::builtin_bots::EmbeddedBotKind::from_server_kind(embedded_kind)
            {
                match SubprocessBot::spawn_embedded(embedded, SUBPROCESS_BOT_TIMEOUT) {
                    Ok(sub) => return ServerBot::Subprocess(AsyncServerBot::new(slot, sub)),
                    Err(err) => {
                        eprintln!(
                            "[tank_server] failed to spawn embedded bot {} (slot {slot}): {err}; falling back to LaikaBot",
                            spec.name
                        );
                    }
                }
            }
            ServerBot::Laika(LaikaBot::new(slot, settings).with_round_start_seed(actual_seed))
        }
        bots::BotExecution::CommunityCommand { command, .. } => {
            if !command.is_empty() {
                let cmd = bots::format_command_line(&command);
                if let Ok(sub) = SubprocessBot::spawn(&cmd, SUBPROCESS_BOT_TIMEOUT) {
                    return ServerBot::Subprocess(AsyncServerBot::new(slot, sub));
                }
                if command[0] == "python" {
                    let mut alt = command.clone();
                    alt[0] = "python3".to_string();
                    let cmd3 = bots::format_command_line(&alt);
                    if let Ok(sub) = SubprocessBot::spawn(&cmd3, SUBPROCESS_BOT_TIMEOUT) {
                        return ServerBot::Subprocess(AsyncServerBot::new(slot, sub));
                    }
                }
                eprintln!(
                    "[tank_server] failed to spawn community bot {} (slot {slot}); falling back to LaikaBot",
                    spec.name
                );
            }
            ServerBot::Laika(LaikaBot::new(slot, settings).with_round_start_seed(actual_seed))
        }
    }
}

fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn tick_interval_duration(tick_hz: u32) -> Duration {
    let hz = u64::from(tick_hz.max(1));
    if 1_000 % hz == 0 {
        Duration::from_millis(1_000 / hz)
    } else {
        Duration::from_nanos(1_000_000_000 / hz)
    }
}

pub(crate) async fn run_room(
    room_id: String,
    tick_hz: u32,
    repo_root: PathBuf,
    telemetry: Arc<TelemetryStore>,
    auto_record: bool,
    mut rx: mpsc::Receiver<RoomCommand>,
) {
    let mut room = Room::with_repo_root_and_telemetry(
        room_id.clone(),
        tick_hz,
        repo_root,
        Some(Arc::clone(&telemetry)),
    )
    .with_auto_record(auto_record);
    let mut ticker = time::interval(tick_interval_duration(tick_hz));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);

    loop {
        let has_match = room.has_active_match();
        tokio::select! {
            biased;
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { break; };
                // Keep command order and checked-start atomic. No tick can run before the start returns;
                // other rooms continue ticking while this lobby probes the interpreter or scans mods.
                let slow=!has_match && matches!(&cmd, RoomCommand::ClientMessage { msg: ClientMsg::HostCommand(
                    HostAction::StartMatch {..} | HostAction::StartMatchChecked {..} | HostAction::AddBot {..}), ..});
                let keep=if slow {
                    let Ok((updated,keep))=tokio::task::spawn_blocking(move || {
                        let keep=room.handle_command(cmd); (room,keep)
                    }).await else { break }; room=updated; keep
                } else { room.handle_command(cmd) };
                if !keep { break; }
                if !has_match && room.has_active_match() {
                    ticker.reset();
                }
            }
            _ = ticker.tick(), if has_match => {
                if !room.step_tick().await {
                    break;
                }
            }
        }
    }
    telemetry.remove_room(&room_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn room_segments_only_after_full_tick_and_saves_partial_tail() {
        use std::fs;
        let dir=std::env::temp_dir().join(format!("tank-seg-{}-{}",std::process::id(),now_unix_ms()));
        let mut room=Room::new_headless_benchmark(8,4399).unwrap();
        // A bot seat's picture travels with every saved segment.
        room.seats[2].portrait=Some(Arc::new(vec![0xFF,0xD8,0xFF,0xE0,2]));
        room.refresh_match_portraits();
        let active=room.active_match.as_mut().unwrap();
        active.repo_root=dir.clone();
        active.auto_record=true;
        active.segment_ticks=Some(3);
        let mut states=vec![active.battle.to_state_bytes()];
        for t in 1..=7 {
            room.seats[0].latest_mouse_aim = MouseAimInput::new(1,100.+f64::from(t), 140.);
            assert!(room.step_headless_tick().is_some());
            let a=room.active_match.as_ref().unwrap();
            assert_eq!(a.recorder.total_ticks(),t%3);
            if t%3==0 || t==7 { states.push(a.battle.to_state_bytes()); }
        }
        drop(room);
        let mut segments=fs::read_dir(dir.join("replays")).unwrap().flatten()
            .filter(|e|e.path().is_file())
            .map(|e|tank_core::TtrepReplay::decode(&fs::read(e.path()).unwrap()).unwrap())
            .collect::<Vec<_>>();
        segments.sort_by_key(|r|r.build_battle().unwrap().tick());
        assert_eq!(segments.iter().map(|r|r.total_ticks).collect::<Vec<_>>(),[3,3,1]);
        assert!(segments.iter().all(|r|r.portraits==[(2,vec![0xFF,0xD8,0xFF,0xE0,2])]));
        for (i,r) in segments.iter().enumerate(){
            let mut b=r.build_battle().unwrap();
            assert_eq!(b.to_state_bytes(),states[i]);
            for t in 0..r.total_ticks {
                assert!(r.step_replay_tick(&mut b,t,&mut vec![],&mut vec![]));
            }
            assert_eq!(b.to_state_bytes(),states[i+1],"segment {i}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn round_log_uses_initial_roles_and_effective_teams() {
        use std::fs;
        let root=std::env::temp_dir().join(format!("tank-teams-{}-{}",std::process::id(),now_unix_ms()));
        for (players,legacy,custom,mode) in [(2,false,false,"1v1"),(4,false,false,"4p_ffa"),
                                               (4,true,false,"2v2"),(4,false,true,"custom_teams")] {
            let dir=root.join(mode);
            let mut room=Room::new_headless_benchmark(players,4399).unwrap();
            room.seats[0].role=SeatRole::BotBridge;
            room.config.team_2v2=legacy;
            if custom {
                for (i,seat) in room.seats.iter_mut().enumerate() { seat.team=Some((i/2) as u8); }
            }
            room.telemetry=Some(Arc::new(TelemetryStore::new(&dir)));
            room.start_match_inner(Some(4399)).unwrap();
            room.seats[0].role=SeatRole::Human;
            let path=dir.join("logs/matches.jsonl");
            for t in 0..6000 {
                room.set_slot_input(0, if t%2==0 {16} else {0});
                room.step_headless_tick().unwrap();
                if path.is_file(){break;}
            }
            let raw=fs::read_to_string(path).unwrap();
            let item:serde_json::Value=serde_json::from_str(raw.lines().next().unwrap()).unwrap();
            assert_eq!(item["mode"],mode);
            let rows=item["players"].as_array().unwrap();
            assert_eq!(rows[0]["is_bot"],true);
            assert_eq!(rows[0]["role"],"bot_bridge");
            assert_eq!(rows[1]["role"],"bot");
            for (i,p) in rows.iter().enumerate(){
                if legacy||custom {assert_eq!(p["team"],i/2);} else {assert!(p["team"].is_null());}
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn t611_fire_edges_bound_and_disconnect_clear_reserved_seat() {
        let mut room = Room::new("fire-reserved".to_owned(), 25);
        let (tx, _rx) = mpsc::channel(32);
        room.handle_join(7, "pilot".into(), SeatRole::Human, None, 777, tx);
        room.handle_client_message(
            7,
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(4399) }),
        );
        for _ in 0..1000 {
            room.set_slot_input(0, 16);
            room.set_slot_input(0, 0);
        }
        assert_eq!(
            room.seats[0].fire_edges.presses,
            HumanFireEdges::MAX_PRESSES
        );
        // Already released on the wire, but still has a full backlog at disconnect.
        room.handle_disconnect(7);
        assert_eq!(room.seats[0].fire_edges.presses, 0);
        let (retx, _rerx) = mpsc::channel(32);
        room.handle_join(8, "pilot".into(), SeatRole::Human, Some(777), 888, retx);
        for _ in 0..=HumanFireEdges::MAX_PRESSES {
            let (frame, _, _) =
                tank_net::decode_server_msg_ext(&room.step_headless_tick().unwrap()).unwrap();
            assert!(matches!(frame, ServerMsg::TickBroadcast(f) if f.inputs[0] == 0));
        }
    }

    #[test]
    fn slow_client_with_full_outbound_queue_is_evicted_while_preserving_match_seat() {
        let mut room = Room::new("slow-test".to_string(), 25);
        // Tiny outbound queue (capacity 1) to simulate a backed-up slow client.
        let (slow_tx, _slow_rx_unpolled) = mpsc::channel::<OutboundFrame>(1);
        let (fast_tx, mut fast_rx) = mpsc::channel::<OutboundFrame>(64);

        room.handle_join(
            1,
            "SlowP1".to_string(),
            SeatRole::Human,
            None,
            111,
            slow_tx,
        );
        room.handle_join(
            2,
            "FastP2".to_string(),
            SeatRole::Human,
            None,
            222,
            fast_tx,
        );
        // Drain FastP2's lobby messages; leave SlowP1's 1-slot channel completely full.
        while fast_rx.try_recv().is_ok() {}
        assert!(room.clients.contains_key(&2));
        // SlowP1's 1-slot queue was filled by Welcome and overflowed on FastP2's LobbyUpdate,
        // so SlowP1 must already be evicted cleanly in lobby mode.
        assert!(
            !room.clients.contains_key(&1),
            "slow client whose outbound queue overflowed must be evicted"
        );
        assert!(
            !room.seats[0].occupied,
            "lobby eviction clears slow client's seat"
        );

        // Now test eviction during an active match: seat & reconnect_token must be reserved.
        let (slow_tx2, _slow_rx2_unpolled) = mpsc::channel::<OutboundFrame>(4);
        room.handle_join(
            3,
            "SlowActive".to_string(),
            SeatRole::Human,
            None,
            333,
            slow_tx2,
        );
        // Start match as FastP2 (now host).
        room.handle_client_message(
            2,
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(42) }),
        );
        assert!(room.has_active_match());
        assert!(room.clients.contains_key(&3));

        // Broadcast enough ticks to overflow SlowActive's 4-slot queue.
        for t in 1..=8u64 {
            let frame = TickFrame {
                tick: t,
                inputs: vec![0, 0],
                server_checksum: None,
            };
            room.broadcast_msg(&ServerMsg::TickBroadcast(frame));
        }

        assert!(
            !room.clients.contains_key(&3),
            "slow client in active match must be evicted once outbound queue overflows"
        );
        assert!(
            room.clients.contains_key(&2),
            "healthy client must remain connected"
        );
        let reserved = room
            .seats
            .iter()
            .find(|s| s.reconnect_token == Some(333))
            .expect("evicted active-match client must keep reserved seat & reconnect_token");
        assert!(reserved.occupied && !reserved.connected);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn async_bot_collect_until_yields_without_blocking_tokio_worker() {
        let (_req_tx, _req_rx) = std_mpsc::sync_channel::<BotWorkerMsg>(1);
        let (resp_tx, resp_rx) = mpsc::unbounded_channel::<(u64, Option<TankInput>, Option<String>, Option<String>, Instant)>();
        let mut bot = AsyncServerBot {
            req_tx: Some(_req_tx),
            resp_rx,
            inbox: Vec::new(),
            pending_reply_say: None,
            pending_reply_thought: None,
            discard_inflight_say: false, expired: false, reply_deadline: None,
            last_input: TankInput::default(),
            in_flight_tick: Some(7),
            dead: false,
        };

        let other_task_ran = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&other_task_ran);
        let expected = TankInput {
            forward: true,
            fire: true,
            ..TankInput::default()
        };

        // On a single-threaded Tokio runtime, if `collect_until` blocked the OS thread,
        // this spawned peer task could NEVER run before the deadline expires.
        tokio::spawn(async move {
            time::sleep(Duration::from_millis(5)).await;
            flag.store(true, Ordering::SeqCst);
            let _ = resp_tx.send((7, Some(expected), None, None, Instant::now()));
        });

        let got = bot
            .collect_until(7, Instant::now() + Duration::from_millis(100))
            .await;
        assert!(
            other_task_ran.load(Ordering::SeqCst),
            "concurrent Tokio task must run while awaiting subprocess bot reply"
        );
        assert_eq!(got, expected);
    }

    #[test]
    fn server_laika_only_receives_visible_snapshot_and_never_sees_cloaked_mines() {
        let mut room = Room::new_headless_benchmark(2, 4399).expect("headless benchmark room");
        let active = room.active_match.as_mut().expect("active match");
        // Equip human slot 0 with Mine and drop a mine, then advance until it cloaks (opacity <= 0).
        assert!(active.battle.debug_set_weapon(0, tank_core::WeaponKind::Mine));
        let fire0 = [
            TankInput {
                fire: true,
                ..TankInput::default()
            },
            TankInput::default(),
        ];
        let idle = [TankInput::default(), TankInput::default()];
        let mut hits = Vec::new();
        active.battle.step_into(&fire0, &mut hits).unwrap();
        let mut cloaked = false;
        for _ in 0..80 {
            active.battle.step_into(&idle, &mut hits).unwrap();
            let full = active.battle.snapshot();
            if full.mines().iter().any(|m| m.opacity <= 0.0) {
                cloaked = true;
                break;
            }
        }
        assert!(cloaked, "mine should cloak within 80 ticks");

        // Replace slot 1's Laika with a brand-new Laika (without opening-pause seed so it scans
        // mines on its very first frame) that has NEVER observed the mine before cloaking.
        let fresh_laika = LaikaBot::new(1, active.options.battle);
        active.server_bots[1] = Some(ServerBot::Laika(fresh_laika));

        // Run one authoritative tick through prepare_tick_and_dispatch:
        // full snapshot contains the cloaked mine, while Laika receives ONLY visible_for(None).
        let _ = room.prepare_tick_and_dispatch().expect("prepare tick");
        let active = room.active_match.as_ref().expect("active match");
        assert!(
            active.snapshot.mines().iter().any(|m| m.opacity <= 0.0),
            "raw authoritative snapshot still holds the cloaked mine"
        );
        let Some(Some(ServerBot::Laika(laika))) = active.server_bots.get(1) else {
            panic!("slot 1 must hold ServerBot::Laika");
        };
        assert_eq!(
            laika.known_mines_count(),
            0,
            "server Laika must never learn of cloaked mines via prepare_tick_and_dispatch"
        );

        // Reverse-verification control: an identically constructed `LaikaBot::new(1, ...)` fed the
        // unfiltered `active.snapshot` on this exact frame DOES record the cloaked mine, proving
        // the test fails immediately if `visible_for(None)` filtering is ever removed.
        let mut control_bot = LaikaBot::new(1, active.options.battle);
        let unfiltered_threats =
            WorldThreats::from_snapshot(active.battle.maze(), &active.snapshot);
        let _ = control_bot.decide_snapshot_with_threats(
            active.battle.maze(),
            &active.snapshot,
            &unfiltered_threats,
        );
        assert!(
            control_bot.known_mines_count() > 0,
            "control Laika fed unfiltered snapshot must record the cloaked mine (got 0)"
        );
    }

    #[test]
    fn online_lobby_teams_are_authoritative_per_seat_and_reject_single_faction_start() {
        let mut room = Room::new("team-sync-test".to_string(), 25);
        let (tx1, mut rx1) = mpsc::channel(16);
        let (tx2, mut rx2) = mpsc::channel(16);
        room.handle_join(1, "Host".into(), SeatRole::Human, None, 101, tx1);
        room.handle_join(2, "Guest".into(), SeatRole::Human, None, 202, tx2);
        while rx1.try_recv().is_ok() {}
        while rx2.try_recv().is_ok() {}

        // 1. Host sets both seats to Red (team 0) -> Guest MUST receive LobbyUpdate with team=Some(0)
        let mut same = [255u8; 8];
        same[0] = 0;
        same[1] = 0;
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::SetTeams { len: 2, teams: same }),
        );
        let guest_msg = match rx2.try_recv().expect("guest receives lobby update") {
            OutboundFrame::Binary(b) => ServerMsg::decode(&b).expect("decode lobby update"),
            OutboundFrame::Pong(_) => panic!("unexpected pong"),
        };
        match guest_msg {
            ServerMsg::LobbyUpdate { seats, .. } => {
                assert_eq!(seats[0].team, Some(0));
                assert_eq!(seats[1].team, Some(0));
            }
            other => panic!("expected LobbyUpdate, got {other:?}"),
        }

        // 2. Starting with all seats on the same team MUST fail with Error 400 (no silent FFA fallback)
        while rx1.try_recv().is_ok() {}
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(4399) }),
        );
        assert!(
            !room.has_active_match(),
            "all-same-team lobby must not silently start as FFA"
        );
        let err_msg = match rx1.try_recv().expect("host receives error") {
            OutboundFrame::Binary(b) => ServerMsg::decode(&b).expect("decode error"),
            OutboundFrame::Pong(_) => panic!("unexpected pong"),
        };
        assert!(matches!(err_msg, ServerMsg::Error { code: 400, .. }));

        // 3. A 3rd seat (Laika) joins with team=None (independent solo) -> 2 Red vs 1 Solo succeeds!
        room.handle_client_message(1, ClientMsg::HostCommand(HostAction::AddLaika));
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(4399) }),
        );
        assert!(room.has_active_match(), "2 Red vs 1 Solo must start cleanly");
        let battle = &room.active_match.as_ref().unwrap().battle;
        assert_eq!(battle.team_of(0), Some(0));
        assert_eq!(battle.team_of(1), Some(0));
        assert_eq!(battle.team_of(2), Some(1));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn team_2v2_say_routes_only_to_teammates_enforces_cooldown_and_records_replay() {
        let mut room = Room::new("team-say-2v2".to_string(), 25);
        let (tx0, mut rx0) = mpsc::channel(32);
        let (tx1, mut rx1) = mpsc::channel(32);
        let (tx2, mut rx2) = mpsc::channel(32);
        let (tx3, mut rx3) = mpsc::channel(32);
        let (tx_spec, mut rx_spec) = mpsc::channel(32);

        room.handle_join(10, "A0".into(), SeatRole::BotBridge, None, 100, tx0);
        room.handle_join(11, "A1".into(), SeatRole::BotBridge, None, 101, tx1);
        room.handle_join(12, "B2".into(), SeatRole::BotBridge, None, 102, tx2);
        room.handle_join(13, "B3".into(), SeatRole::BotBridge, None, 103, tx3);
        room.handle_join(14, "Spec".into(), SeatRole::Spectator, None, 104, tx_spec);

        room.handle_client_message(
            10,
            ClientMsg::HostCommand(HostAction::SetConfig(RoomConfig {
                max_tanks: 4,
                team_2v2: true,
                ..RoomConfig::default()
            })),
        );
        room.handle_client_message(
            10,
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(4399) }),
        );
        assert!(room.has_active_match());
        for rx in [&mut rx0, &mut rx1, &mut rx2, &mut rx3, &mut rx_spec] {
            while rx.try_recv().is_ok() {}
        }

        let decode_next_tick = |rx: &mut mpsc::Receiver<OutboundFrame>| -> Vec<NetTeamMsg> {
            match rx.try_recv().expect("expected TickBroadcast frame") {
                OutboundFrame::Binary(b) => {
                    let (msg, _, team_msgs) =
                        tank_net::decode_server_msg_ext(&b).expect("decode TickBroadcast ext");
                    assert!(matches!(msg, ServerMsg::TickBroadcast(_)));
                    team_msgs
                }
                OutboundFrame::Pong(_) => panic!("unexpected Pong"),
            }
        };

        // Slot 0 sends an overlong (>64 chars) message at pre_tick == 0, followed by an InputTick
        // without `say` before the server tick runs (must NOT overwrite pending_say).
        let overlong = "集火右上角敌方坦克".repeat(12); // 108 chars > 64
        let expected_64 = tank_core::sanitize_team_msg(&overlong).unwrap();
        assert_eq!(expected_64.chars().count(), tank_core::MAX_TEAM_MSG_CHARS);

        room.handle_command(RoomCommand::ClientMessage {
            client_id: 10,
            msg: ClientMsg::InputTick {
                tick: 0,
                input_byte: 0x01,
                client_checksum: None,
            },
            mouse_aim: None,
            display: vec![],
            say: Some(overlong),
        });
        room.handle_command(RoomCommand::ClientMessage {
            client_id: 10,
            msg: ClientMsg::InputTick {
                tick: 0,
                input_byte: 0x03,
                client_checksum: None,
            },
            mouse_aim: None,
            display: vec![],
            say: None,
        });

        assert!(room.step_tick().await);
        // Teammate slot 1 receives the 64-char truncated message; sender and opponents get []; formal spectators see every team.
        assert_eq!(
            decode_next_tick(&mut rx1),
            vec![NetTeamMsg {
                from: 0,
                tick: 0,
                text: expected_64.clone(),
            }]
        );
        assert!(decode_next_tick(&mut rx0).is_empty());
        assert!(decode_next_tick(&mut rx2).is_empty());
        assert!(decode_next_tick(&mut rx3).is_empty());
        assert_eq!(decode_next_tick(&mut rx_spec).len(),1);

        // Within 5 ticks (pre_tick == 1..=4), slot 0 sends another message -> dropped by rate limit.
        for pre_t in 1..5u64 {
            if pre_t == 1 || pre_t == 4 {
                room.handle_command(RoomCommand::ClientMessage {
                    client_id: 10,
                    msg: ClientMsg::InputTick {
                        tick: pre_t,
                        input_byte: 0,
                        client_checksum: None,
                    },
                    mouse_aim: None,
                    display: vec![],
                    say: Some("spam within 5-tick cooldown".to_string()),
                });
            }
            assert!(room.step_tick().await);
            for rx in [&mut rx0, &mut rx1, &mut rx2, &mut rx3, &mut rx_spec] {
                assert!(decode_next_tick(rx).is_empty());
            }
        }

        // At pre_tick == 5 (cooldown satisfied: 5 >= 0 + 5), slot 0's message goes through again.
        room.handle_command(RoomCommand::ClientMessage {
            client_id: 10,
            msg: ClientMsg::InputTick {
                tick: 5,
                input_byte: 0,
                client_checksum: None,
            },
            mouse_aim: None,
            display: vec![],
            say: Some("  ready\r\nflank  ".to_string()),
        });
        assert!(room.step_tick().await);
        assert_eq!(
            decode_next_tick(&mut rx1),
            vec![NetTeamMsg {
                from: 0,
                tick: 5,
                text: "ready  flank".to_string(),
            }]
        );
        assert!(decode_next_tick(&mut rx0).is_empty());
        assert!(decode_next_tick(&mut rx2).is_empty());
        assert!(decode_next_tick(&mut rx3).is_empty());
        assert_eq!(decode_next_tick(&mut rx_spec).len(),1);

        // Replay recorder captured only the accepted (non-rate-limited) team messages at exact 0-based ticks.
        let replay = room
            .active_match
            .as_ref()
            .unwrap()
            .recorder
            .build_replay(1)
            .expect("build recorded replay");
        assert_eq!(
            replay.team_messages(),
            vec![(0, 0, expected_64.as_str()), (5, 0, "ready  flank")]
        );
    }

    #[test]
    fn host_adding_bots_before_setting_teams_preserves_assigned_teams_on_match_start() {
        let mut room = Room::new("t05-add-bots-then-set-teams".to_string(), 25);
        let (tx_host, mut rx_host) = mpsc::channel(32);
        room.handle_join(1, "Host".into(), SeatRole::Human, None, 101, tx_host);

        // Configure 4-seat custom-team room (`team_2v2: false` so teams come solely from `SetTeams`).
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::SetConfig(RoomConfig {
                max_tanks: 4,
                team_2v2: false,
                ..RoomConfig::default()
            })),
        );

        // T0.5 sequence: add all 3 AI bots (Laika, Master4399, Sniper) BEFORE sending `SetTeams`.
        for bot_kind in [0u8, 1u8, 2u8] {
            room.handle_client_message(
                1,
                ClientMsg::HostCommand(HostAction::AddBot { bot_kind }),
            );
        }
        assert_eq!(
            room.seats.iter().filter(|s| s.occupied).count(),
            4,
            "host + 3 AI bots must occupy all 4 seats before SetTeams"
        );
        while rx_host.try_recv().is_ok() {}

        let teams = [0, 0, 1, 1, 0, 0, 0, 0];
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::SetTeams { len: 4, teams }),
        );

        let lobby_echo = match rx_host.try_recv().expect("host receives SetTeams LobbyUpdate") {
            OutboundFrame::Binary(b) => ServerMsg::decode(&b).expect("decode LobbyUpdate"),
            OutboundFrame::Pong(_) => panic!("unexpected Pong"),
        };
        match lobby_echo {
            ServerMsg::LobbyUpdate { seats, .. } => {
                assert_eq!(seats.len(), 4);
                assert_eq!(
                    [seats[0].team, seats[1].team, seats[2].team, seats[3].team],
                    [Some(0), Some(0), Some(1), Some(1)]
                );
            }
            other => panic!("expected LobbyUpdate after SetTeams, got {other:?}"),
        }

        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(4399) }),
        );
        assert!(
            room.has_active_match(),
            "match with 4 occupied seats and 2 distinct teams must start cleanly"
        );

        let active = room.active_match.as_ref().expect("active match");
        assert_eq!(
            [0usize, 1, 2, 3].map(|slot| active.battle.team_of(slot)),
            [Some(0), Some(0), Some(1), Some(1)],
            "authoritative battle must preserve [0, 0, 1, 1] teams and never degrade to FFA"
        );
        assert_eq!(
            [0usize, 1, 2, 3].map(|slot| active.snapshot.team_of(slot)),
            [Some(0), Some(0), Some(1), Some(1)],
            "initial RenderSnapshot must also preserve [0, 0, 1, 1] teams"
        );
    }

    #[test]
    fn start_match_checked_rejects_join_leave_role_swap_and_team_change_with_409_and_starts_when_matched() {
        let mut room = Room::new("start-match-checked-race".to_string(), 25);
        let (tx_host, mut rx_host) = mpsc::channel(32);
        let (tx_p2, _rx_p2) = mpsc::channel(32);
        room.handle_join(1, "Host".into(), SeatRole::Human, None, 101, tx_host);
        room.handle_client_message(1, ClientMsg::HostCommand(HostAction::AddLaika));
        room.handle_join(2, "Guest".into(), SeatRole::Human, None, 202, tx_p2);

        let mut teams = [255u8; 8];
        teams[0] = 0;
        teams[1] = 0;
        teams[2] = 1;
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::SetTeams { len: 3, teams }),
        );
        while rx_host.try_recv().is_ok() {}

        let make_checked = |specs: &[ExpectedSeatSpec]| -> ClientMsg {
            let mut arr = [ExpectedSeatSpec::default(); MAX_PLAYERS];
            for (i, s) in specs.iter().enumerate() {
                arr[i] = *s;
            }
            ClientMsg::HostCommand(HostAction::StartMatchChecked {
                seed: Some(4399),
                expected_len: specs.len() as u8,
                expected_seats: arr,
            })
        };
        let assert_409 = |rx: &mut mpsc::Receiver<OutboundFrame>, ctx: &str| {
            let frame = rx.try_recv().unwrap_or_else(|_| panic!("expected 409 Error ({ctx})"));
            match frame {
                OutboundFrame::Binary(b) => match ServerMsg::decode(&b).unwrap() {
                    ServerMsg::Error { code, message } => {
                        assert_eq!(code, 409, "expected code 409 ({ctx})");
                        assert_eq!(message, "房间座位或队伍已变化，已取消开局，请确认后重试");
                    }
                    other => panic!("expected Error(409) ({ctx}), got {other:?}"),
                },
                OutboundFrame::Pong(_) => panic!("unexpected Pong ({ctx})"),
            }
        };

        let expected_3 = [
            ExpectedSeatSpec {
                slot: 0,
                role: SeatRole::Human,
                team: Some(0),
            },
            ExpectedSeatSpec {
                slot: 1,
                role: SeatRole::ServerLaika,
                team: Some(0),
            },
            ExpectedSeatSpec {
                slot: 2,
                role: SeatRole::Human,
                team: Some(1),
            },
        ];

        // 1. Extra player joined before StartMatchChecked arrived -> 409, stays in Lobby!
        let (tx_extra, _rx_extra) = mpsc::channel(32);
        room.handle_join(3, "LateJoiner".into(), SeatRole::Human, None, 303, tx_extra);
        while rx_host.try_recv().is_ok() {}
        room.handle_client_message(1, make_checked(&expected_3));
        assert!(!room.has_active_match());
        assert_409(&mut rx_host, "extra player joined");

        // 2. Extra player leaves AND Guest leaves -> 409, stays in Lobby!
        room.handle_disconnect(3);
        room.handle_disconnect(2);
        while rx_host.try_recv().is_ok() {}
        room.handle_client_message(1, make_checked(&expected_3));
        assert!(!room.has_active_match());
        assert_409(&mut rx_host, "player left");

        // 3. Role swap on slot 1 (ServerLaika -> Human) with identical slot & team -> 409!
        room.handle_client_message(1, ClientMsg::HostCommand(HostAction::RemoveLaika));
        let (tx_h1, _rx_h1) = mpsc::channel(32);
        room.handle_join(4, "SwappedHuman".into(), SeatRole::Human, None, 404, tx_h1);
        let mut two_teams = [255u8; 8];
        two_teams[0] = 0;
        two_teams[1] = 1;
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::SetTeams {
                len: 2,
                teams: two_teams,
            }),
        );
        while rx_host.try_recv().is_ok() {}
        let stale_bot_expectation = [
            ExpectedSeatSpec {
                slot: 0,
                role: SeatRole::Human,
                team: Some(0),
            },
            ExpectedSeatSpec {
                slot: 1,
                role: SeatRole::ServerLaika,
                team: Some(1),
            },
        ];
        room.handle_client_message(1, make_checked(&stale_bot_expectation));
        assert!(!room.has_active_match());
        assert_409(&mut rx_host, "role swapped Bot -> Human");

        // 4. Team changed on slot 1 (Some(1) -> Some(2)) -> 409!
        two_teams[1] = 2;
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::SetTeams {
                len: 2,
                teams: two_teams,
            }),
        );
        while rx_host.try_recv().is_ok() {}
        let stale_team_expectation = [
            ExpectedSeatSpec {
                slot: 0,
                role: SeatRole::Human,
                team: Some(0),
            },
            ExpectedSeatSpec {
                slot: 1,
                role: SeatRole::Human,
                team: Some(1),
            },
        ];
        room.handle_client_message(1, make_checked(&stale_team_expectation));
        assert!(!room.has_active_match());
        assert_409(&mut rx_host, "team changed");

        // 5. Non-seat Spectator joining does NOT block StartMatchChecked, and matching spec starts cleanly!
        let (tx_spec, _rx_spec) = mpsc::channel(32);
        room.handle_join(5, "Observer".into(), SeatRole::Spectator, None, 505, tx_spec);
        while rx_host.try_recv().is_ok() {}
        let exact_expectation = [
            ExpectedSeatSpec {
                slot: 0,
                role: SeatRole::Human,
                team: Some(0),
            },
            ExpectedSeatSpec {
                slot: 1,
                role: SeatRole::Human,
                team: Some(2),
            },
        ];
        room.handle_client_message(1, make_checked(&exact_expectation));
        assert!(room.has_active_match(), "matching StartMatchChecked must start match");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn brawl_active_match_snapshots_carry_next_brawl_crate_tick_trailer() {
        let mut room = Room::new("brawl-snap-due".to_string(), 25);
        let (tx_host, mut rx_host) = mpsc::channel(256);
        room.handle_join(1, "Host".into(), SeatRole::Human, None, 101, tx_host);
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::SetConfig(RoomConfig {
                brawl_mode: true,
                crate_interval_mult: 0.05,
                ..RoomConfig::default()
            })),
        );
        room.handle_client_message(
            1,
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(4399) }),
        );
        assert!(room.has_active_match());

        // Step ticks until first crate wave finishes and server schedules `next_brawl_crate_tick`.
        let mut scheduled_due = None;
        for _ in 0..200 {
            assert!(room.step_tick().await);
            while rx_host.try_recv().is_ok() {}
            if let Some(due) = room
                .active_match
                .as_ref()
                .and_then(|a| a.next_brawl_crate_tick)
            {
                scheduled_due = Some(due);
                break;
            }
        }
        let due = scheduled_due.expect("brawl match must schedule next_brawl_crate_tick");

        // 1) RequestSnapshot carries exact `due` decodable via `decode_state_snapshot_brawl_due`.
        room.handle_client_message(1, ClientMsg::RequestSnapshot { from_tick: 0 });
        let req_raw = match rx_host.try_recv().expect("RequestSnapshot reply") {
            OutboundFrame::Binary(b) => (*b).clone(),
            OutboundFrame::Pong(_) => panic!("unexpected Pong"),
        };
        assert_eq!(tank_net::decode_state_snapshot_brawl_due(&req_raw), Some(due));
        assert!(matches!(
            tank_net::decode_server_msg_ext(&req_raw).unwrap().0,
            ServerMsg::StateSnapshot { .. }
        ));

        // 2) Mid-match reconnect & mid-match spectator join snapshots also carry `due`.
        room.handle_disconnect(1);
        let (tx_re, mut rx_re) = mpsc::channel(32);
        room.handle_join(2, "Host".into(), SeatRole::Human, Some(101), 999, tx_re);
        let mut saw_reconnect_due = false;
        while let Ok(OutboundFrame::Binary(b)) = rx_re.try_recv() {
            if matches!(ServerMsg::decode(&b), Ok(ServerMsg::StateSnapshot { .. })) {
                assert_eq!(tank_net::decode_state_snapshot_brawl_due(&b), Some(due));
                saw_reconnect_due = true;
            }
        }
        assert!(saw_reconnect_due, "reconnect StateSnapshot must carry brawl due tick");

        // 3) Stepping up to `due` triggers periodic brawl crate broadcast snapshot carrying `due + BRAWL_CRATE_INTERVAL_TICKS`.
        let mut saw_periodic_due = false;
        while room.current_tick() < due {
            assert!(room.step_tick().await);
            while let Ok(OutboundFrame::Binary(b)) = rx_re.try_recv() {
                if matches!(ServerMsg::decode(&b), Ok(ServerMsg::StateSnapshot { .. })) {
                    assert_eq!(
                        tank_net::decode_state_snapshot_brawl_due(&b),
                        Some(due + tank_core::BRAWL_CRATE_INTERVAL_TICKS)
                    );
                    saw_periodic_due = true;
                }
            }
        }
        assert!(saw_periodic_due, "brawl crate spawn snapshot must carry next due tick");
    }
}

#[cfg(test)]
mod mode_tests {
    use super::*;
    // Replay the real builder parameters through Room, a local GameSession and a
    // NetClient receiving only the lobby echo + MatchStart (no corrective snapshot).
    #[test]
    fn t12_builder_seed_team_formation_and_map_match_local_and_net() {
        use tank_client::{net_client::NetClient, DuelPreset, GameSession, MatchSetup, SlotRole};
        use tank_core::MatchMode;
        let mut local = GameSession::new(4399, None);
        for mode in [MatchMode::Classic, MatchMode::Brawl, MatchMode::ItemSame, MatchMode::ItemDifferent] {
            for large_maze in [false, true] {
                for (team_2v2, teams) in [
                    (true, vec![Some(0), Some(0), Some(1), Some(1)]),
                    (false, vec![Some(0), Some(0), Some(1), Some(1)]),
                    (false, vec![Some(0), Some(1), Some(0), Some(1)]),
                    (false, vec![None, None, Some(1), Some(1)]),
                    (false, vec![None; 4]),
                    (false, vec![Some(0), Some(0), Some(1), Some(1), None, None]),
                    (false, vec![None; 8]),
                ] {
                    let count = teams.len();
                    let cfg = RoomConfig {
                        mode, team_2v2, large_maze, spread_spawns: true,
                        max_tanks: count as u8, ..RoomConfig::default()
                    };
                    let mut room = Room::new_headless_benchmark(count as u8, 4399).unwrap();
                    room.config = cfg;
                    for (seat, &team) in room.seats.iter_mut().zip(&teams) {
                        seat.team = team;
                    }
                    room.start_match_inner(Some(4399)).unwrap();
                    let mut setup = MatchSetup::from_preset(DuelPreset::VsLaika, false, large_maze, 5, 4399);
                    setup.slots.resize(count, SlotRole::Laika);
                    setup.teams = teams.clone();
                    setup.mode = mode;
                    local.start_match(setup);
                    let lobby = ServerMsg::LobbyUpdate {
                        host_slot: Some(0), config: cfg, seats: room.lobby_seats(),
                    };
                    let mut net = NetClient::new();
                    net.on_ws_binary(&lobby.encode(), 0.).unwrap();
                    let active = room.active_match.as_mut().unwrap();
                    let start = ServerMsg::MatchStart(active.match_start_info(Some(0)));
                    net.on_ws_binary(&start.encode(), 0.).unwrap();
                    let label = format!("{mode:?} large={large_maze} teams={teams:?} flag={team_2v2}");
                    let want_large = large_maze || count >= 5;
                    assert_eq!(active.fixed_maze.is_some(), want_large, "{label}");
                    if want_large {
                        let want = MazeOptions::large_dims(count);
                        assert_eq!(active.battle.maze().dimensions(), want, "{label}");
                    }
                    for other in [local.battle(), net.battle().unwrap()] {
                        assert_eq!(other.to_state_bytes(), active.battle.to_state_bytes(), "{label}");
                    }
                    local.restart_round();
                    active.battle.restart_round().unwrap();
                    assert_eq!(local.battle().to_state_bytes(), active.battle.to_state_bytes(), "{label}");
                }
            }
        }
    }

    #[test]
    fn t12_pre_builder_room_flags_keep_old_large_map_and_formation() {
        // The old 2v2 shortcut implies a large maze. Explicit teams used to
        // suppress its formation; without the new independent spread flag keep it.
        let map = Some(MazeOptions { width: 10, height: 7, open_dead_ends: false });
        for (shortcut, explicit) in [(true, false), (true, true), (false, true)] {
            let mut room = Room::new_headless_benchmark(4, 4399).unwrap();
            room.config.team_2v2 = shortcut;
            let mut expected = Battle::new_configured_round(
                4, room.config.to_battle_options(), if shortcut { map } else { None },
                4399, shortcut, shortcut && !explicit,
            ).unwrap();
            if explicit {
                for (i, seat) in room.seats.iter_mut().enumerate() {
                    seat.team = Some((i / 2) as u8);
                }
                expected.set_custom_teams(&[0, 0, 1, 1]).unwrap();
            }
            room.start_match_inner(Some(4399)).unwrap();
            assert_eq!(room.active_match.as_ref().unwrap().battle.to_state_bytes(), expected.to_state_bytes());
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn t12_room_and_reconnect_snapshot_keep_active_and_pending_modes() {
        use tank_core::MatchMode;
        for mode in [MatchMode::Classic,MatchMode::Brawl,MatchMode::ItemSame,MatchMode::ItemDifferent] {
            let mut room=Room::new("modes".into(),25);
            let (a,mut ar)=mpsc::channel(256);let (b,mut br)=mpsc::channel(256);
            room.handle_join(1,"a".into(),SeatRole::Human,None,101,a);
            room.handle_join(2,"b".into(),SeatRole::Human,None,102,b);
            let cfg=RoomConfig{mode,..RoomConfig::default()};
            room.handle_host_action(1,HostAction::SetConfig(cfg));
            room.start_match_inner(Some(4399)).unwrap();
            let mut control=Battle::new_configured_round(2,cfg.to_battle_options(),None,4399,false,false).unwrap();
            control.start_mode(mode,4399,0);
            for tick in 1..=126 {
                assert!(room.step_tick().await);control.step(&[TankInput::default();2]).unwrap();
                let m=room.active_match.as_ref().unwrap();
                assert_eq!(m.battle.to_state_bytes(),control.to_state_bytes(),"tick {tick}");
                assert_eq!(m.battle.last_events(),control.last_events());
                assert_eq!(m.next_brawl_crate_tick,None);
                while ar.try_recv().is_ok(){}while br.try_recv().is_ok(){}
                if tick==74{
                    room.handle_host_action(1,HostAction::SetConfig(RoomConfig{mode:mode.next(),..cfg}));
                    control.queue_mode(mode.next(),4399);
                    let m=room.active_match.as_ref().unwrap();
                    assert_eq!(m.match_start_info(Some(0)).mode,mode);
                    assert_eq!(room.config.mode,mode.next());
                    assert_eq!(m.battle.next_mode(),mode.next());
                    let recovered=Battle::from_state_bytes(&m.battle.to_state_bytes()).unwrap();
                    assert_eq!(recovered.to_state_bytes(),control.to_state_bytes());
                }
            }
            room.handle_host_action(1,HostAction::RestartRound);
            control.restart_round().unwrap();
            assert_eq!(room.active_match.as_ref().unwrap().battle.to_state_bytes(),control.to_state_bytes());
        }
    }
}

#[cfg(test)]
mod visibility_tests {
    use super::*;
    use tank_core::{BotProfile, DisplayEvent};
    fn drain(rx: &mut mpsc::Receiver<OutboundFrame>)->Vec<tank_net::ServerDisplay> {
        let mut out=vec![];
        while let Ok(OutboundFrame::Binary(b))=rx.try_recv() {out.push(tank_net::decode_server_display(&b).unwrap());}
        out
    }
    fn portraits(frames: &[tank_net::ServerDisplay]) -> Vec<(u8, usize)> {
        frames.iter().filter_map(|f| match &f.0 {
            ServerMsg::Portrait { slot, bytes } => Some((*slot, bytes.len())),
            _ => None,
        }).collect()
    }

    #[tokio::test]
    async fn portraits_reach_only_clients_that_asked_and_clear_when_the_seat_empties() {
        let jpeg = tank_net::stand_in_jpeg(144, 192, 9);
        let mut room = Room::new("portraits".into(), 25);
        let (a_tx, mut a_rx) = mpsc::channel(128);
        let (b_tx, mut b_rx) = mpsc::channel(128);
        let (old_tx, mut old_rx) = mpsc::channel(128);
        room.handle_join(1, "a".into(), SeatRole::Human, None, 11, a_tx);
        room.handle_join(2, "b".into(), SeatRole::Human, None, 12, b_tx);
        room.handle_join(3, "old".into(), SeatRole::Spectator, None, 13, old_tx);
        room.handle_client_message(2, ClientMsg::SetPortrait { bytes: vec![] });
        room.handle_client_message(1, ClientMsg::SetPortrait { bytes: jpeg.clone() });
        let _ = drain(&mut a_rx);
        assert_eq!(portraits(&drain(&mut b_rx)), [(0, jpeg.len())]);
        assert!(portraits(&drain(&mut old_rx)).is_empty(), "a client that never asked gets none");

        // Changing again at once is refused; a bad file is refused.
        room.handle_client_message(1, ClientMsg::SetPortrait { bytes: tank_net::stand_in_jpeg(144, 192, 8) });
        assert!(drain(&mut a_rx).iter().any(|f| matches!(f.0, ServerMsg::Error { code: 429, .. })));
        room.handle_client_message(2, ClientMsg::SetPortrait { bytes: b"<svg/>".to_vec() });
        assert!(drain(&mut b_rx).iter().any(|f| matches!(f.0, ServerMsg::Error { code: 400, .. })));
        // A small file that claims a picture too big to decode is a bad file too.
        room.handle_client_message(2, ClientMsg::SetPortrait { bytes: tank_net::stand_in_jpeg(u16::MAX, u16::MAX, 1) });
        assert!(drain(&mut b_rx).iter().any(|f| matches!(f.0, ServerMsg::Error { code: 400, .. })));
        assert!(room.seats[1].portrait.is_none());

        // A spectator that asks late gets what is already there but cannot set one.
        let (c_tx, mut c_rx) = mpsc::channel(128);
        room.handle_join(4, "watch".into(), SeatRole::Spectator, None, 14, c_tx);
        let _ = drain(&mut c_rx);
        room.handle_client_message(4, ClientMsg::SetPortrait { bytes: jpeg.clone() });
        assert_eq!(portraits(&drain(&mut c_rx)), [(0, jpeg.len())]);
        assert!(portraits(&drain(&mut b_rx)).is_empty());

        // The seat empties in the lobby: everyone who can show pictures drops it.
        room.handle_disconnect(1);
        assert_eq!(portraits(&drain(&mut b_rx)), [(0, 0)]);
        assert_eq!(portraits(&drain(&mut c_rx)), [(0, 0)]);
        assert!(portraits(&drain(&mut old_rx)).is_empty());
        assert!(room.seats[0].portrait.is_none());
    }

    #[tokio::test]
    async fn the_host_sets_a_server_bots_portrait_and_others_cannot() {
        let jpeg = tank_net::stand_in_jpeg(144, 192, 7);
        let anim = tank_net::encode_animated_portrait(144, 192, &[120, 120], &tank_net::stand_in_jpeg(144, 384, 7)).unwrap();
        let mut room = Room::new("bot-portraits".into(), 25);
        let (a_tx, mut a_rx) = mpsc::channel(128);
        let (b_tx, mut b_rx) = mpsc::channel(128);
        room.handle_join(1, "host".into(), SeatRole::Human, None, 11, a_tx);
        room.handle_join(2, "guest".into(), SeatRole::Human, None, 12, b_tx);
        room.handle_client_message(1, ClientMsg::HostCommand(HostAction::AddLaika));
        let bot = room.seats.iter().find(|s| s.is_server_bot()).unwrap().slot;
        room.handle_client_message(2, ClientMsg::SetPortrait { bytes: vec![] });
        let _ = (drain(&mut a_rx), drain(&mut b_rx));

        // A guest may not dress the host's bot, nor someone else's seat.
        room.handle_client_message(2, ClientMsg::SetSeatPortrait { slot: bot, bytes: jpeg.clone() });
        assert!(drain(&mut b_rx).iter().any(|f| matches!(f.0, ServerMsg::Error { code: 403, .. })));
        room.handle_client_message(2, ClientMsg::SetSeatPortrait { slot: 0, bytes: jpeg.clone() });
        assert!(drain(&mut b_rx).iter().any(|f| matches!(f.0, ServerMsg::Error { code: 403, .. })));
        assert!(room.seats[usize::from(bot)].portrait.is_none() && room.seats[0].portrait.is_none());

        // The host may, with an animated picture, and everyone who asked sees it.
        room.handle_client_message(1, ClientMsg::SetSeatPortrait { slot: bot, bytes: anim.clone() });
        assert_eq!(portraits(&drain(&mut b_rx)), [(bot, anim.len())]);
        assert_eq!(portraits(&drain(&mut a_rx)), [(bot, anim.len())]);

        // Removing the bot clears its picture for everyone.
        room.handle_client_message(1, ClientMsg::HostCommand(HostAction::RemoveLaika));
        assert!(portraits(&drain(&mut b_rx)).contains(&(bot, 0)));
    }

    #[tokio::test]
    async fn t13_normal_modbot_exit_replaces_profile_and_clears_thought_at_handover() {
        use std::fs;
        use tank_core::TtrepReplay;
        let dir = std::env::temp_dir().join(format!("tank-controller-{}-{}", std::process::id(), now_unix_ms()));
        let bot = dir.join("mods/bots/short");
        fs::create_dir_all(&bot).unwrap();
        fs::write(bot.join("bot.json"),
            r#"{"id":"short","name":"Short","author":"Test","version":"1","command":["python","bot.py"]}"#).unwrap();
        fs::write(bot.join("bot.py"), r#"import json, sys
for index, line in enumerate(sys.stdin):
    obs = json.loads(line)
    print(json.dumps(dict(round=obs["round"], tick=obs["tick"], thought="waiting")), flush=True)
    if index == 5:
        break
"#).unwrap();

        let mut room = Room::with_repo_root("controller".into(), 25, dir.clone());
        let (human, mut hr) = mpsc::channel(128);
        let (observer, mut sr) = mpsc::channel(128);
        room.handle_join(1, "host".into(), SeatRole::Human, None, 11, human);
        room.handle_join(2, "spec".into(), SeatRole::Spectator, None, 12, observer);
        room.handle_host_action(1, HostAction::AddBot { bot_kind: 10 });
        room.handle_host_action(1, HostAction::StartMatch { seed: Some(4399) });
        let old = BotProfile::new("Short", "Test", "1", "");
        let new = BotProfile::new("Laika", "Pure 4399", "4.0", "");
        assert_eq!(room.active_match.as_ref().unwrap().display.profile(1), Some(&old));
        let mut change = None;
        let mut shown = false;
        for _ in 0..32 {
            assert!(room.step_tick().await);
            let active = room.active_match.as_ref().unwrap();
            let tick = active.battle.tick();
            let frames = drain(&mut sr);
            let public = drain(&mut hr);
            let replacement = DisplayEvent::Profile { slot: 1, info: new.clone() };
            assert!(!public.iter().flat_map(|f| &f.4).any(|ev| matches!(ev, DisplayEvent::Thought { .. })));
            if matches!(active.server_bots[1], Some(ServerBot::Laika(_))) {
                assert_eq!(active.display.profile(1), Some(&new));
                assert_eq!(active.display.thought(1, tick), None);
                assert!(frames.iter().any(|f| f.4.contains(&replacement) &&
                    f.4.contains(&DisplayEvent::Thought { slot: 1, text: String::new(), remaining: 0 })));
                assert!(public.iter().any(|f| f.4.contains(&replacement)));
                change = Some(tick as u32);
                break;
            }
            shown |= active.display.thought(1, tick) == Some("waiting");
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let tick = change.expect("the six-reply program exited normally");
        assert!(shown);
        let (late, mut rx) = mpsc::channel(32);
        room.handle_join(3, "late".into(), SeatRole::Spectator, None, 13, late);
        let frames = drain(&mut rx);
        let snap = frames.iter().find(|f| matches!(f.0, ServerMsg::StateSnapshot { .. })).unwrap();
        assert_eq!(snap.4, [DisplayEvent::Profile { slot: 1, info: new.clone() }]);
        let active = room.active_match.as_ref().unwrap();
        let bytes = active.recorder.build_replay(1).unwrap().encode().unwrap();
        let replay = TtrepReplay::decode(&bytes).unwrap();
        assert_eq!(replay.display_at(tick-1).profile(1), Some(&old));
        assert_eq!(replay.display_at(tick-1).thought(1, u64::from(tick-1)), Some("waiting"));
        assert_eq!(replay.display_at(tick).profile(1), Some(&new));
        assert_eq!(replay.display_at(tick).thought(1, u64::from(tick)), None);

        room.handle_host_action(1, HostAction::RestartRound);
        let active = room.active_match.as_ref().unwrap();
        let next = active.recorder.build_replay(0).unwrap().display_at(0);
        assert_eq!(next.profile(1), Some(&new));
        assert_eq!(next.thought(1, 0), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn t13_visibility_assignment_temporary_spectator_reconnect_and_recording() {
        let mut room=Room::new("t13".into(),25);
        let mut peers:Vec<_>=(0..7).map(|_|mpsc::channel(32)).collect();
        for (i,role) in [SeatRole::BotBridge,SeatRole::Human,SeatRole::Human,SeatRole::BotBridge,SeatRole::Spectator].into_iter().enumerate(){
            room.handle_join(10+i as u32,format!("seat{i}"),role,None,100+i as u128,peers[i].0.clone());
        }
        room.handle_client_message(10,ClientMsg::HostCommand(HostAction::SetConfig(RoomConfig{
            max_tanks:4,team_2v2:true,..RoomConfig::default()
        })));
        room.handle_client_message(10,ClientMsg::HostCommand(HostAction::StartMatch{seed:Some(4399)}));
        // A still-connected participant may be provisionally slotless, not a spectator.
        room.handle_join(15,"reclaim".into(),SeatRole::Human,Some(102),105,peers[5].0.clone());
        room.handle_join(16,"spec".into(),SeatRole::Spectator,Some(102),106,peers[6].0.clone());
        for (_,r) in &mut peers {drain(r);}
        room.active_match.as_mut().unwrap().segment_ticks=Some(1);
        let intent=ClientMsg::InputTick{tick:0,input_byte:0,client_checksum:None};
        let profile=BotProfile::new("sample","author","v1","teal");
        let display=vec![
            DisplayEvent::Profile{slot:3,info:profile.clone()},
            DisplayEvent::Thought{slot:3,text:"ready".into(),remaining:1}
        ];
        room.handle_client_message_ext(10,intent.clone(),None,Some("hi".into()),display.clone());
        room.handle_client_message_ext(11,intent,None,Some("human denied".into()),display);
        assert!(room.step_tick().await);
        for (i,(_,rx)) in peers.iter_mut().enumerate() {
            let frames=drain(rx);
            let (_,_,team,receipt,shown)=frames.iter().find(|s|matches!(s.0,ServerMsg::TickBroadcast(_))).unwrap();
            assert_eq!(team.len(),usize::from(matches!(i,1|4)));
            assert_eq!(receipt.is_some(),i==0);
            assert!(shown.contains(&DisplayEvent::Profile{slot:0,info:profile.clone()}));
            assert_eq!(shown.len(),1+usize::from(matches!(i,0|1|4)));
            assert_eq!(shown.contains(&DisplayEvent::Thought{slot:0,text:"ready".into(),remaining:50}),matches!(i,0|1|4));
            room.handle_client_message(10+i as u32,ClientMsg::RequestSnapshot{from_tick:0});
            let snap=drain(rx);
            assert_eq!(snap[0].4,*shown);
        }
        // A bridge cannot replace a registered author or reset its
        // per-seat cooldown by supplying a different claimed slot.
        let intent=ClientMsg::InputTick{tick:1,input_byte:0,client_checksum:None};
        room.handle_client_message_ext(10, intent, None, None, vec![
            DisplayEvent::Profile { slot: 2, info: BotProfile::new("other", "", "", "") },
            DisplayEvent::Thought { slot: 2, text: "updated".into(), remaining: 50 },
        ]);
        let active=room.active_match.as_mut().unwrap();
        let tail=active.recorder.build_replay(0).unwrap();
        assert_eq!(tail.display_at(0).thought(0,0),Some("ready"));
        assert_eq!(tail.display_at(0).thought(0,50),None);
        active.segment_ticks=None;
        assert!(room.step_tick().await);
        let active = room.active_match.as_ref().unwrap();
        assert_eq!(active.display.profile(0), Some(&profile));
        assert_eq!(active.display.thought(0, 2), Some("ready"));
        assert_eq!(active.display.profile(2), None);
        assert_eq!(active.display.thought(2, 2), None);
        room.handle_disconnect(11);
        let (tx,mut reclaimed)=mpsc::channel(32);
        room.handle_join(21,"reclaimed".into(),SeatRole::Human,Some(101),201,tx);
        let frames=drain(&mut reclaimed);
        assert!(frames.iter().any(|f|matches!(f.0,ServerMsg::StateSnapshot{..}) && f.4.len()==2));
        room.handle_disconnect(10);
        assert!(room.active_match.as_ref().unwrap().display.thought(0,2).is_none());
        let (tx, _receiver) = mpsc::channel(32);
        room.handle_join(22, "back".into(), SeatRole::BotBridge, Some(100), 222, tx);
        assert_eq!(room.clients[&22].slot, Some(0));
        let update = |room: &mut Room, tick| {
            let action = ClientMsg::InputTick { tick, input_byte: 0, client_checksum: None };
            let event = DisplayEvent::Thought { slot: 0, text: "back".into(), remaining: 50 };
            room.handle_client_message_ext(22, action, None, None, vec![event]);
        };
        update(&mut room, 2);
        assert!(room.step_tick().await);
        assert_eq!(room.active_match.as_ref().unwrap().display.thought(0, 3), None);
        let frames=drain(&mut reclaimed);
        assert!(frames.iter().any(|f| f.4.contains(&DisplayEvent::Thought{slot:0,text:String::new(),remaining:0})));
        let tail=room.active_match.as_ref().unwrap().recorder.build_replay(1).unwrap();
        assert_eq!(tail.display_at(2).thought(0,2),None);
        assert!(room.step_tick().await);
        assert!(room.step_tick().await);
        update(&mut room, 5);
        assert!(room.step_tick().await);
        assert_eq!(room.active_match.as_ref().unwrap().display.thought(0, 6), Some("back"));
    }
}
