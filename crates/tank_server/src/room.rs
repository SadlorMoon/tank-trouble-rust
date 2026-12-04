//! Authoritative per-room lobby, 25Hz deterministic simulation loop, server-side
//! `LaikaBot` execution, team-isolated tactical ping routing, and desync self-healing.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tank_ai::{LaikaBot, WorldThreats};
use tank_arena::replay_io::ArenaReplay;
use tank_core::{
    Battle, BattleOptions, Hit, MazeOptions, RenderSnapshot, RoundPhase, TankInput, TeamPing,
    TeamPingBoard, TeamPingKind, MAX_TANKS,
};
use tank_ladder::TrackId;
use tank_net::{
    decode_input_byte, encode_input_byte, HostAction, LobbySeat, MatchStartInfo, NetPing,
    RoomConfig, SeatRole, ServerMsg, TickFrame,
};
use tokio::sync::mpsc;
use tokio::time::{self, MissedTickBehavior};

use crate::http_api::{sanitize_id_segment, ReplayHub};

/// Maximum number of recent `(tick, state_checksum)` entries kept for desync detection.
const CHECKSUM_HISTORY_CAPACITY: usize = 64;
/// Minimum ticks between accepted pings from the same sender slot.
const PING_THROTTLE_TICKS: u64 = 15;
/// Period (in ticks) for attaching `server_checksum` to `TickBroadcast`.
const CHECKSUM_BROADCAST_INTERVAL: u64 = 25;

/// Outbound handle to a connected client's WebSocket writer task.
#[derive(Clone, Debug)]
pub struct ClientSender {
    tx: mpsc::Sender<Vec<u8>>,
}

impl ClientSender {
    pub fn new(tx: mpsc::Sender<Vec<u8>>) -> Self {
        Self { tx }
    }

    /// Best-effort non-blocking send of an already-encoded protocol frame.
    /// Returns `false` if the client channel is closed or saturated.
    pub fn send_raw(&self, frame: Vec<u8>) -> bool {
        self.tx.try_send(frame).is_ok()
    }

    /// Encode and enqueue a `ServerMsg` without blocking the room actor.
    pub fn send_msg(&self, msg: &ServerMsg) -> bool {
        self.send_raw(msg.encode())
    }
}

/// Commands routed from WebSocket connection tasks into a room actor.
#[derive(Debug)]
pub enum RoomCommand {
    Join {
        client_id: u32,
        player_name: String,
        role: SeatRole,
        preferred_team: Option<u8>,
        sender: ClientSender,
    },
    ConfigureSeat {
        client_id: u32,
        team: Option<u8>,
        ready: bool,
    },
    HostCommand {
        client_id: u32,
        action: HostAction,
    },
    InputTick {
        client_id: u32,
        tick: u64,
        input_byte: u8,
        ping: Option<NetPing>,
        client_checksum: Option<u64>,
    },
    RequestSnapshot {
        client_id: u32,
        from_tick: u64,
    },
    Ping {
        client_id: u32,
        client_time_ms: u64,
    },
    Disconnect {
        client_id: u32,
    },
}

/// Handle held by the room registry and connection tasks to communicate with a room actor.
#[derive(Clone, Debug)]
pub struct RoomHandle {
    pub generation: u64,
    tx: mpsc::UnboundedSender<RoomCommand>,
}

impl RoomHandle {
    pub fn send(&self, cmd: RoomCommand) -> Result<(), RoomCommand> {
        self.tx.send(cmd).map_err(|err| err.0)
    }

    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SeatOccupant {
    Client { client_id: u32, role: SeatRole },
    ServerLaika,
}

#[derive(Clone, Debug)]
struct SeatEntry {
    slot: u8,
    occupant: Option<SeatOccupant>,
    team: Option<u8>,
    ready: bool,
    name: String,
}

impl SeatEntry {
    fn empty(slot: u8) -> Self {
        Self {
            slot,
            occupant: None,
            team: None,
            ready: false,
            name: String::new(),
        }
    }

    fn to_lobby_seat(&self) -> LobbySeat {
        let (occupied, role) = match &self.occupant {
            Some(SeatOccupant::Client { role, .. }) => (true, *role),
            Some(SeatOccupant::ServerLaika) => (true, SeatRole::ServerLaika),
            None => (false, SeatRole::Human),
        };
        LobbySeat {
            slot: self.slot,
            occupied,
            role,
            team: self.team,
            ready: self.ready,
            name: self.name.clone(),
        }
    }
}

#[derive(Clone, Debug)]
struct ConnectedClient {
    client_id: u32,
    name: String,
    role: SeatRole,
    lobby_slot: Option<u8>,
    match_slot: Option<u8>,
    sender: ClientSender,
}

#[derive(Clone, Debug)]
struct MatchSlotInfo {
    name: String,
    team: Option<u8>,
    is_laika: bool,
    client_id: Option<u32>,
}

/// Output of stepping one authoritative match tick.
#[derive(Clone, Debug)]
pub struct TickStepOutput {
    pub tick: u64,
    pub inputs: Vec<u8>,
    pub raw_pings: Vec<NetPing>,
    pub server_checksum: Option<u64>,
    pub latest_checksum: u64,
    pub round_completed: bool,
}

/// Self-contained deterministic match simulation state (usable both inside the live
/// WebSocket room actor and directly in headless performance benchmarks).
pub struct ActiveMatch {
    pub start_info: MatchStartInfo,
    pub battle: Battle,
    slots: Vec<MatchSlotInfo>,
    laika_bots: Vec<Option<LaikaBot>>,
    ping_board: TeamPingBoard,
    render_snapshot: RenderSnapshot,
    world_threats: WorldThreats,
    hits_buf: Vec<Hit>,
    scratch_pings: Vec<TeamPing>,
    delay_ticks: u8,
    latest_inputs: Vec<u8>,
    delayed_inputs: Vec<VecDeque<(u64, u8)>>,
    pending_client_pings: Vec<NetPing>,
    last_ping_tick: Vec<Option<u64>>,
    checksum_history: VecDeque<(u64, u64)>,
    track: TrackId,
    replay: Option<ArenaReplay>,
    last_persisted_ticks: usize,
}

impl ActiveMatch {
    /// Construct a new deterministic match from pre-validated options and seat metadata.
    pub fn new(
        seed: u64,
        maze: MazeOptions,
        options: BattleOptions,
        delay_ticks: u8,
        participants: Vec<(String, Option<u8>, bool, Option<u32>)>,
    ) -> Result<Self, String> {
        let tank_count = participants.len();
        if !(1..=MAX_TANKS).contains(&tank_count) {
            return Err(format!("invalid tank count: {tank_count}"));
        }
        let battle = Battle::new_random_round_with_options(tank_count, options, Some(maze), seed)
            .map_err(|e| format!("failed to create battle: {e}"))?;
        let render_snapshot = battle.snapshot();
        let initial_checksum = render_snapshot.state_checksum();

        let mut bot_names = Vec::with_capacity(tank_count);
        let mut slots = Vec::with_capacity(tank_count);
        let mut laika_bots = Vec::with_capacity(tank_count);

        for (idx, (name, team, is_laika, client_id)) in participants.into_iter().enumerate() {
            bot_names.push(name.clone());
            slots.push(MatchSlotInfo {
                name,
                team,
                is_laika,
                client_id,
            });
            let bot = if is_laika {
                Some(LaikaBot::new(idx, options.battle).with_round_start_seed(seed))
            } else {
                None
            };
            laika_bots.push(bot);
        }

        let mut ping_board = TeamPingBoard::new();
        ping_board.sync(battle.round_number(), battle.tick());

        let mut checksum_history = VecDeque::with_capacity(CHECKSUM_HISTORY_CAPACITY);
        checksum_history.push_back((battle.tick(), initial_checksum));

        let start_info = MatchStartInfo {
            seed,
            tank_count: tank_count as u8,
            maze,
            options,
            bot_names,
            your_slot: None,
        };

        Ok(Self {
            start_info,
            battle,
            slots,
            laika_bots,
            ping_board,
            render_snapshot,
            world_threats: WorldThreats::new(),
            hits_buf: Vec::with_capacity(tank_count),
            scratch_pings: Vec::with_capacity(16),
            delay_ticks: delay_ticks.min(10),
            latest_inputs: vec![0u8; tank_count],
            delayed_inputs: vec![VecDeque::new(); tank_count],
            pending_client_pings: Vec::new(),
            last_ping_tick: vec![None; tank_count],
            checksum_history,
            track: TrackId::CodeBotFfa,
            replay: None,
            last_persisted_ticks: 0,
        })
    }

    /// Enable tick-by-tick `.ttrep` replay recording on this active match.
    pub fn with_replay_recording(mut self, track: TrackId) -> Self {
        let teams: Vec<Option<u8>> = self.slots.iter().map(|s| s.team).collect();
        let replay = ArenaReplay::new(
            self.start_info.seed,
            self.slots.len(),
            self.start_info.maze,
            self.start_info.bot_names.clone(),
        )
        .with_teams(&teams)
        .with_battle_options(&self.start_info.options);
        self.track = track;
        self.replay = Some(replay);
        self.last_persisted_ticks = 0;
        self
    }

    pub fn delay_ticks(&self) -> u8 {
        self.delay_ticks
    }

    pub fn track(&self) -> TrackId {
        self.track
    }

    pub fn latest_checksum(&self) -> u64 {
        self.render_snapshot.state_checksum()
    }

    pub fn replay(&self) -> Option<&ArenaReplay> {
        self.replay.as_ref()
    }

    pub fn has_unpersisted_replay_ticks(&self) -> bool {
        self.replay
            .as_ref()
            .is_some_and(|r| r.tick_count() > self.last_persisted_ticks)
    }

    pub fn mark_replay_persisted(&mut self) {
        if let Some(r) = &self.replay {
            self.last_persisted_ticks = r.tick_count();
        }
    }

    pub fn tank_count(&self) -> usize {
        self.slots.len()
    }

    pub fn slot_team(&self, slot: usize) -> Option<u8> {
        self.slots.get(slot).and_then(|s| s.team)
    }

    pub fn start_info_for(&self, your_slot: Option<u8>) -> MatchStartInfo {
        let mut info = self.start_info.clone();
        info.your_slot = your_slot;
        info
    }

    /// Record an input byte from a connected client for `slot`.
    pub fn set_client_input(&mut self, slot: usize, input_byte: u8) {
        if slot >= self.slots.len() || self.slots[slot].is_laika {
            return;
        }
        let sanitized = input_byte & 0x1F;
        if self.delay_ticks == 0 {
            self.latest_inputs[slot] = sanitized;
        } else {
            let apply_tick = self.battle.tick().saturating_add(u64::from(self.delay_ticks));
            let queue = &mut self.delayed_inputs[slot];
            if let Some(back) = queue.back_mut() {
                if back.0 == apply_tick {
                    back.1 = sanitized;
                    return;
                }
            }
            let max_depth = usize::from(self.delay_ticks).saturating_add(2).max(4);
            while queue.len() >= max_depth {
                queue.pop_front();
            }
            queue.push_back((apply_tick, sanitized));
        }
    }

    /// Neutralize a disconnected client's input so their tank stops instead of spinning forever.
    pub fn clear_client_slot(&mut self, slot: usize) {
        if let Some(info) = self.slots.get_mut(slot) {
            info.client_id = None;
            if !info.is_laika {
                self.latest_inputs[slot] = 0;
                self.delayed_inputs[slot].clear();
            }
        }
    }

    /// Attempt to reclaim a previously disconnected non-Laika slot by player name.
    pub fn try_reclaim_slot(&mut self, player_name: &str, client_id: u32) -> Option<u8> {
        if player_name.is_empty() {
            return None;
        }
        for (idx, info) in self.slots.iter_mut().enumerate() {
            if !info.is_laika && info.client_id.is_none() && info.name == player_name {
                info.client_id = Some(client_id);
                return Some(idx as u8);
            }
        }
        None
    }

    /// Validate, sanitize, throttle, and record an incoming `NetPing` from a connected client.
    pub fn submit_client_ping(&mut self, slot: usize, raw: NetPing) -> bool {
        let Some(info) = self.slots.get(slot) else {
            return false;
        };
        if info.is_laika {
            return false;
        }
        // Drop pings from FFA players (`team == None`).
        let Some(team) = info.team else {
            return false;
        };
        if !raw.position.x.is_finite() || !raw.position.y.is_finite() {
            return false;
        }
        if let TeamPingKind::Focus { target } = raw.kind {
            if target >= self.slots.len() {
                return false;
            }
        }
        let current_tick = self.battle.tick();
        self.ping_board.sync(self.battle.round_number(), current_tick);
        if let Some(prev) = self.last_ping_tick[slot] {
            if current_tick.saturating_sub(prev) < PING_THROTTLE_TICKS {
                return false;
            }
        }
        self.last_ping_tick[slot] = Some(current_tick);

        let sanitized = NetPing {
            sender: slot as u8,
            team,
            tick: current_tick,
            kind: raw.kind,
            position: raw.position,
        };
        self.ping_board.push(TeamPing::from(sanitized));
        self.pending_client_pings.push(sanitized);
        true
    }

    /// Look up the authoritative server checksum for `tick` in the 64-tick history ring.
    pub fn checksum_at(&self, tick: u64) -> Option<u64> {
        self.checksum_history
            .iter()
            .rev()
            .find_map(|&(t, c)| (t == tick).then_some(c))
    }

    /// Filter a slice of pings according to strict team-isolation visibility rules:
    /// - Spectator (`slot == None`): receives ALL pings.
    /// - Team player (`team == Some(t)`): receives ONLY pings where `p.team == t`.
    /// - FFA player (`team == None`, non-spectator): receives NO pings.
    pub fn filter_pings_for_viewer(&self, viewer_slot: Option<u8>, pings: &[NetPing]) -> Vec<NetPing> {
        match viewer_slot {
            None => pings.to_vec(),
            Some(slot) => match self.slot_team(usize::from(slot)) {
                Some(team) => pings.iter().copied().filter(|p| p.team == team).collect(),
                None => Vec::new(),
            },
        }
    }

    /// Build a team-filtered `ServerMsg::StateSnapshot` for a given viewer slot.
    pub fn build_snapshot_msg(&self, viewer_slot: Option<u8>) -> ServerMsg {
        let all_active: Vec<NetPing> = self
            .ping_board
            .all()
            .iter()
            .copied()
            .map(NetPing::from)
            .collect();
        let active_pings = self.filter_pings_for_viewer(viewer_slot, &all_active);
        ServerMsg::StateSnapshot {
            tick: self.battle.tick(),
            round: self.battle.round_number(),
            state_bytes: self.battle.to_state_bytes(),
            active_pings,
        }
    }

    /// Restart the current round deterministically, clearing tactical pings and checksum history.
    pub fn restart_round(&mut self) -> Result<(), String> {
        self.battle
            .restart_round()
            .map_err(|e| format!("failed to restart round: {e}"))?;
        self.battle.snapshot_into(&mut self.render_snapshot);
        self.ping_board = TeamPingBoard::new();
        self.ping_board
            .sync(self.battle.round_number(), self.battle.tick());
        self.pending_client_pings.clear();
        self.last_ping_tick.fill(None);
        self.checksum_history.clear();
        self.checksum_history
            .push_back((self.battle.tick(), self.render_snapshot.state_checksum()));
        Ok(())
    }

    /// Advance the authoritative simulation by one 25Hz tick, stepping all server-side
    /// `LaikaBot`s with shared `WorldThreats` and team-isolated `TeamPingBoard`.
    pub fn step_tick(&mut self) -> Result<TickStepOutput, String> {
        let pre_tick = self.battle.tick();
        let pre_round = self.battle.round_number();
        let pre_phase = self.battle.phase();
        self.ping_board.sync(pre_round, pre_tick);

        // Apply any delayed inputs scheduled for `pre_tick`.
        if self.delay_ticks > 0 {
            for (slot, queue) in self.delayed_inputs.iter_mut().enumerate() {
                while let Some(&(apply_tick, byte)) = queue.front() {
                    if apply_tick <= pre_tick {
                        queue.pop_front();
                        self.latest_inputs[slot] = byte;
                    } else {
                        break;
                    }
                }
            }
        }

        let tank_count = self.slots.len();
        let mut input_bytes = vec![0u8; tank_count];
        let mut tank_inputs = vec![TankInput::default(); tank_count];
        let mut tick_pings = std::mem::take(&mut self.pending_client_pings);

        let has_laika = self.laika_bots.iter().any(Option::is_some);
        if has_laika {
            // Avoid cloning the snapshot unless hidden settled mines exist on the field.
            let has_hidden_mines = self
                .render_snapshot
                .mines()
                .iter()
                .any(|m| m.opacity <= 0.0);
            let visible_owned = if has_hidden_mines {
                Some(self.render_snapshot.visible_for(None))
            } else {
                None
            };
            let ai_snap = visible_owned.as_ref().unwrap_or(&self.render_snapshot);

            self.world_threats.update(self.battle.maze(), ai_snap);

            let mut laika_emitted: Vec<NetPing> = Vec::new();
            for slot in 0..tank_count {
                if let Some(bot) = self.laika_bots[slot].as_mut() {
                    let team = self.slots[slot].team;
                    self.scratch_pings.clear();
                    if team.is_some() {
                        self.scratch_pings
                            .extend(self.ping_board.visible_for(team, slot).copied());
                    }
                    let input = bot.input_with_world_and_pings(
                        self.battle.maze(),
                        ai_snap,
                        Some(&self.world_threats),
                        &self.scratch_pings,
                    );
                    let byte = encode_input_byte(input);
                    input_bytes[slot] = byte;
                    tank_inputs[slot] = input;

                    if let (Some(team_id), Some(raw_ping)) = (team, bot.pending_ping()) {
                        let net_ping = NetPing {
                            sender: slot as u8,
                            team: team_id,
                            tick: pre_tick,
                            kind: raw_ping.kind,
                            position: raw_ping.position,
                        };
                        laika_emitted.push(net_ping);
                    }
                }
            }

            for net_ping in laika_emitted {
                self.ping_board.push(TeamPing::from(net_ping));
                tick_pings.push(net_ping);
            }
        }

        for slot in 0..tank_count {
            if self.laika_bots[slot].is_none() {
                let byte = self.latest_inputs[slot] & 0x1F;
                input_bytes[slot] = byte;
                tank_inputs[slot] = decode_input_byte(byte);
            }
        }

        let new_tick = self
            .battle
            .step_into(&tank_inputs, &mut self.hits_buf)
            .map_err(|e| format!("battle step failed: {e}"))?;

        if let Some(replay) = self.replay.as_mut() {
            let frame_index = replay.tick_count();
            for &net_ping in &tick_pings {
                replay.push_ping(frame_index, TeamPing::from(net_ping));
            }
            replay.frames.extend_from_slice(&input_bytes);
        }

        self.battle.snapshot_into(&mut self.render_snapshot);
        self.ping_board.sync(self.battle.round_number(), new_tick);

        let checksum = self.render_snapshot.state_checksum();
        if self.checksum_history.len() >= CHECKSUM_HISTORY_CAPACITY {
            self.checksum_history.pop_front();
        }
        self.checksum_history.push_back((new_tick, checksum));

        let post_phase = self.battle.phase();
        let round_completed = !matches!(pre_phase, RoundPhase::Frozen { .. })
            && matches!(post_phase, RoundPhase::Frozen { .. });
        let server_checksum = (new_tick % CHECKSUM_BROADCAST_INTERVAL == 0).then_some(checksum);

        Ok(TickStepOutput {
            tick: new_tick,
            inputs: input_bytes,
            raw_pings: tick_pings,
            server_checksum,
            latest_checksum: checksum,
            round_completed,
        })
    }
}

/// Callback invoked when a room becomes empty and shuts down so the registry can prune it.
pub type RoomCleanupFn = Box<dyn FnOnce(&str, u64) + Send + 'static>;

/// Per-room state owned exclusively by its room actor task.
struct RoomState {
    room_id: String,
    config: RoomConfig,
    seats: Vec<SeatEntry>,
    clients: HashMap<u32, ConnectedClient>,
    host_client_id: Option<u32>,
    active_match: Option<ActiveMatch>,
    match_counter: u64,
    tick_interval: Duration,
    verbose: bool,
    record_replays: bool,
    replay_hub: Option<Arc<ReplayHub>>,
}

impl RoomState {
    fn new(
        room_id: String,
        tick_hz: u32,
        verbose: bool,
        record_replays: bool,
        replay_hub: Option<Arc<ReplayHub>>,
    ) -> Self {
        let config = RoomConfig::default();
        let seats = (0..config.max_tanks).map(SeatEntry::empty).collect();
        let clamped_hz = tick_hz.max(1);
        let tick_interval = Duration::from_nanos(1_000_000_000u64 / u64::from(clamped_hz));
        Self {
            room_id,
            config,
            seats,
            clients: HashMap::new(),
            host_client_id: None,
            active_match: None,
            match_counter: 0,
            tick_interval,
            verbose,
            record_replays,
            replay_hub,
        }
    }

    fn persist_active_replay(&mut self, reason: &str) {
        if !self.record_replays {
            return;
        }
        let Some(hub) = self.replay_hub.as_ref().cloned() else {
            return;
        };
        let Some(active) = self.active_match.as_mut() else {
            return;
        };
        if !active.has_unpersisted_replay_ticks() {
            return;
        }
        let room_seg = sanitize_id_segment(&self.room_id, "room", 32);
        let round = active.battle.round_number();
        let checksum_hex = format!("{:016x}", active.latest_checksum());
        let replay_id = format!("{room_seg}_r{round}_{checksum_hex}");
        let scores = active.battle.scores().to_vec();
        let track = active.track();

        let save_res = active.replay().map(|replay| {
            hub.store_arena_replay(replay_id.clone(), track, scores, checksum_hex, replay)
        });
        match save_res {
            Some(Ok(summary)) => {
                active.mark_replay_persisted();
                self.log(&format!(
                    "persisted replay '{}' ({} ticks, {} bytes, reason={reason})",
                    summary.filename, summary.total_ticks, summary.bytes
                ));
            }
            Some(Err(err)) => {
                self.log(&format!(
                    "failed to persist replay '{replay_id}' (reason={reason}): {err}"
                ));
            }
            None => {}
        }
    }

    fn log(&self, msg: &str) {
        if self.verbose {
            eprintln!("[tank_server][room:{}] {}", self.room_id, msg);
        }
    }

    fn lobby_update_msg(&self) -> ServerMsg {
        ServerMsg::LobbyUpdate {
            room_id: self.room_id.clone(),
            seats: self.seats.iter().map(SeatEntry::to_lobby_seat).collect(),
            in_match: self.active_match.is_some(),
            config: self.config,
        }
    }

    fn broadcast_lobby(&self) {
        let raw = self.lobby_update_msg().encode();
        for client in self.clients.values() {
            client.sender.send_raw(raw.clone());
        }
    }

    fn send_error(&self, client_id: u32, code: u16, message: impl Into<String>) {
        if let Some(client) = self.clients.get(&client_id) {
            client.sender.send_msg(&ServerMsg::Error {
                code,
                message: message.into(),
            });
        }
    }

    fn find_open_seat(&self) -> Option<usize> {
        self.seats.iter().position(|s| s.occupant.is_none())
    }

    fn next_laika_name(&self) -> String {
        for idx in 1..=MAX_TANKS {
            let candidate = format!("Laika-{idx}");
            if !self.seats.iter().any(|s| s.name == candidate) {
                return candidate;
            }
        }
        format!("Laika-{}", MAX_TANKS + 1)
    }

    fn normalize_team(team: Option<u8>) -> Option<u8> {
        team.filter(|t| (1..=4).contains(t))
    }

    fn handle_join(
        &mut self,
        client_id: u32,
        player_name: String,
        role: SeatRole,
        preferred_team: Option<u8>,
        sender: ClientSender,
    ) {
        if role == SeatRole::ServerLaika {
            sender.send_msg(&ServerMsg::Error {
                code: 400,
                message: "cannot join room directly as ServerLaika".into(),
            });
            return;
        }

        let name = if player_name.trim().is_empty() {
            format!("Player-{client_id}")
        } else {
            player_name
        };
        let preferred_team = Self::normalize_team(preferred_team);

        let mut lobby_slot = None;
        let mut match_slot = None;

        if let Some(active) = self.active_match.as_mut() {
            // Mid-match join: allow non-spectator reconnect to reclaim a disconnected slot
            // with matching name, otherwise attach as a spectator (`slot = None`).
            if role != SeatRole::Spectator {
                match_slot = active.try_reclaim_slot(&name, client_id);
            }
        } else if role != SeatRole::Spectator {
            if let Some(idx) = self.find_open_seat() {
                let seat = &mut self.seats[idx];
                seat.occupant = Some(SeatOccupant::Client { client_id, role });
                seat.team = preferred_team;
                seat.ready = false;
                seat.name = name.clone();
                lobby_slot = Some(idx as u8);
            }
        }

        let effective_slot = if self.active_match.is_some() {
            match_slot
        } else {
            lobby_slot
        };

        // First non-spectator player becomes host.
        let is_non_spectator = role != SeatRole::Spectator;
        if self.host_client_id.is_none() && is_non_spectator {
            self.host_client_id = Some(client_id);
        }
        let is_host = self.host_client_id == Some(client_id);

        let client = ConnectedClient {
            client_id,
            name: name.clone(),
            role,
            lobby_slot,
            match_slot,
            sender: sender.clone(),
        };
        self.clients.insert(client_id, client);

        self.log(&format!(
            "client #{client_id} ('{name}', role={role:?}) joined (slot={effective_slot:?}, is_host={is_host}, in_match={})",
            self.active_match.is_some()
        ));

        sender.send_msg(&ServerMsg::Welcome {
            room_id: self.room_id.clone(),
            client_id,
            your_slot: effective_slot,
            is_host,
            config: self.config,
        });
        self.broadcast_lobby();

        // Late-join / spectator / reconnect mid-match: sync immediately with MatchStart + StateSnapshot!
        if let Some(active) = &self.active_match {
            let start_info = active.start_info_for(match_slot);
            sender.send_msg(&ServerMsg::MatchStart(start_info));
            let snapshot_msg = active.build_snapshot_msg(match_slot);
            sender.send_msg(&snapshot_msg);
            self.log(&format!(
                "sent mid-match snapshot to client #{client_id} (tick={}, round={}, slot={match_slot:?})",
                active.battle.tick(),
                active.battle.round_number()
            ));
        }
    }

    fn handle_configure_seat(&mut self, client_id: u32, team: Option<u8>, ready: bool) {
        if self.active_match.is_some() {
            self.send_error(client_id, 409, "cannot configure seat during an active match");
            return;
        }
        let Some(slot) = self.clients.get(&client_id).and_then(|c| c.lobby_slot) else {
            self.send_error(client_id, 400, "spectators cannot configure a seat");
            return;
        };
        if let Some(seat) = self.seats.get_mut(usize::from(slot)) {
            seat.team = Self::normalize_team(team);
            seat.ready = ready;
        }
        self.broadcast_lobby();
    }

    fn handle_host_command(&mut self, client_id: u32, action: HostAction) {
        if self.host_client_id != Some(client_id) {
            self.send_error(client_id, 403, "only the room host can execute host commands");
            return;
        }

        match action {
            HostAction::SetConfig(mut cfg) => {
                if self.active_match.is_some() {
                    self.send_error(client_id, 409, "cannot change room config during an active match");
                    return;
                }
                cfg.max_tanks = cfg.max_tanks.clamp(2, MAX_TANKS as u8);
                cfg.delay_ticks = cfg.delay_ticks.clamp(0, 10);
                self.config = cfg;

                let new_len = usize::from(cfg.max_tanks);
                if self.seats.len() > new_len {
                    for removed in self.seats.drain(new_len..) {
                        if let Some(SeatOccupant::Client { client_id: cid, .. }) = removed.occupant
                        {
                            if let Some(c) = self.clients.get_mut(&cid) {
                                c.lobby_slot = None;
                                let is_host = self.host_client_id == Some(cid);
                                c.sender.send_msg(&ServerMsg::Welcome {
                                    room_id: self.room_id.clone(),
                                    client_id: cid,
                                    your_slot: None,
                                    is_host,
                                    config: self.config,
                                });
                            }
                        }
                    }
                } else {
                    while self.seats.len() < new_len {
                        let slot = self.seats.len() as u8;
                        self.seats.push(SeatEntry::empty(slot));
                    }
                }
                self.broadcast_lobby();
            }
            HostAction::AddLaika { team } => {
                if self.active_match.is_some() {
                    self.send_error(client_id, 409, "cannot add Laika bot during an active match");
                    return;
                }
                let Some(idx) = self.find_open_seat() else {
                    self.send_error(client_id, 409, "room has no open seat for Laika bot");
                    return;
                };
                let name = self.next_laika_name();
                let seat = &mut self.seats[idx];
                seat.occupant = Some(SeatOccupant::ServerLaika);
                seat.team = Self::normalize_team(team);
                seat.ready = true;
                seat.name = name;
                self.broadcast_lobby();
            }
            HostAction::RemoveLaika => {
                if self.active_match.is_some() {
                    self.send_error(client_id, 409, "cannot remove Laika bot during an active match");
                    return;
                }
                let Some(idx) = self
                    .seats
                    .iter()
                    .rposition(|s| matches!(s.occupant, Some(SeatOccupant::ServerLaika)))
                else {
                    self.send_error(client_id, 404, "no Laika bot in room to remove");
                    return;
                };
                self.seats[idx] = SeatEntry::empty(idx as u8);
                self.broadcast_lobby();
            }
            HostAction::StartMatch { seed } => {
                self.start_match(client_id, seed);
            }
            HostAction::RestartRound => {
                self.persist_active_replay("restart_round");
                let (tick, round, state_bytes) = {
                    let Some(active) = self.active_match.as_mut() else {
                        self.send_error(client_id, 409, "no active match to restart");
                        return;
                    };
                    if let Err(err) = active.restart_round() {
                        self.send_error(client_id, 500, err);
                        return;
                    }
                    (
                        active.battle.tick(),
                        active.battle.round_number(),
                        active.battle.to_state_bytes(),
                    )
                };
                self.log(&format!(
                    "host #{client_id} restarted round -> round {round} at tick {tick}"
                ));
                let snapshot_raw = ServerMsg::StateSnapshot {
                    tick,
                    round,
                    state_bytes,
                    active_pings: Vec::new(),
                }
                .encode();
                for client in self.clients.values() {
                    client.sender.send_raw(snapshot_raw.clone());
                }
            }
        }
    }

    fn start_match(&mut self, requester_id: u32, seed: Option<u64>) {
        self.persist_active_replay("match_replaced");
        let occupied_count = self.seats.iter().filter(|s| s.occupant.is_some()).count();
        if occupied_count == 0 {
            self.send_error(requester_id, 400, "need at least 1 seated player to start match");
            return;
        }
        // Solo quick-start convenience: if only 1 seat is occupied, auto-add 1 Laika bot.
        if occupied_count == 1 {
            if let Some(open_idx) = self.find_open_seat() {
                let solo_team = self
                    .seats
                    .iter()
                    .find_map(|s| s.occupant.as_ref().and(s.team));
                let laika_team = solo_team.map(|t| if t == 1 { 2 } else { 1 });
                let name = self.next_laika_name();
                let seat = &mut self.seats[open_idx];
                seat.occupant = Some(SeatOccupant::ServerLaika);
                seat.team = laika_team;
                seat.ready = true;
                seat.name = name;
            } else {
                self.send_error(requester_id, 400, "need at least 2 seats to start match");
                return;
            }
        }

        let mut participants = Vec::new();
        let mut participant_roles = Vec::new();
        let mut client_to_match_slot: HashMap<u32, u8> = HashMap::new();
        for seat in &self.seats {
            let Some(occupant) = &seat.occupant else {
                continue;
            };
            let match_slot = participants.len() as u8;
            match occupant {
                SeatOccupant::Client { client_id, role } => {
                    client_to_match_slot.insert(*client_id, match_slot);
                    participant_roles.push(*role);
                    participants.push((seat.name.clone(), seat.team, false, Some(*client_id)));
                }
                SeatOccupant::ServerLaika => {
                    participant_roles.push(SeatRole::ServerLaika);
                    participants.push((seat.name.clone(), seat.team, true, None));
                }
            }
        }

        let tank_count = participants.len();
        if tank_count < 2 {
            self.send_error(requester_id, 400, "need at least 2 tanks to start match");
            return;
        }

        let maze = if self.config.arena_balanced {
            MazeOptions::for_arena(tank_count)
        } else {
            MazeOptions::default()
        };

        let mut options = if self.config.arena_balanced {
            BattleOptions::arena(tank_count)
        } else {
            BattleOptions::default()
        };
        options.friendly_fire = self.config.friendly_fire;
        options.teams = [None; MAX_TANKS];
        for (idx, (_, team, _, _)) in participants.iter().enumerate() {
            options.teams[idx] = *team;
        }

        self.match_counter = self.match_counter.wrapping_add(1);
        let actual_seed = seed.unwrap_or_else(|| {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() as u64);
            nanos ^ self.match_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        });

        let track = infer_room_track(&options.teams[..tank_count], &participant_roles, self.config.delay_ticks);

        let mut active = match ActiveMatch::new(
            actual_seed,
            maze,
            options,
            self.config.delay_ticks,
            participants,
        ) {
            Ok(m) => m,
            Err(err) => {
                self.send_error(requester_id, 500, err);
                return;
            }
        };
        if self.record_replays {
            active = active.with_replay_recording(track);
        }

        for client in self.clients.values_mut() {
            client.match_slot = client_to_match_slot.get(&client.client_id).copied();
        }

        self.log(&format!(
            "match started by host #{requester_id}: tanks={tank_count}, seed={actual_seed}, maze={}x{}, arena={}",
            maze.width, maze.height, self.config.arena_balanced
        ));

        self.active_match = Some(active);
        self.broadcast_lobby();

        if let Some(active) = &self.active_match {
            for client in self.clients.values() {
                let info = active.start_info_for(client.match_slot);
                client.sender.send_msg(&ServerMsg::MatchStart(info));
            }
        }
    }

    fn handle_input_tick(
        &mut self,
        client_id: u32,
        tick: u64,
        input_byte: u8,
        ping: Option<NetPing>,
        client_checksum: Option<u64>,
    ) {
        let Some((match_slot, sender)) = self
            .clients
            .get(&client_id)
            .map(|c| (c.match_slot, c.sender.clone()))
        else {
            return;
        };
        let desync_heal = {
            let Some(active) = self.active_match.as_mut() else {
                return;
            };

            if let Some(slot) = match_slot {
                active.set_client_input(usize::from(slot), input_byte);
                if let Some(raw_ping) = ping {
                    active.submit_client_ping(usize::from(slot), raw_ping);
                }
            }

            client_checksum.and_then(|reported| {
                let expected = active.checksum_at(tick)?;
                (reported != expected)
                    .then(|| (reported, expected, active.build_snapshot_msg(match_slot)))
            })
        };

        if let Some((reported, expected, snapshot_msg)) = desync_heal {
            self.log(&format!(
                "desync detected for client #{client_id} at tick {tick} (client={reported:#018x}, server={expected:#018x}); pushing StateSnapshot"
            ));
            sender.send_msg(&snapshot_msg);
        }
    }

    fn handle_request_snapshot(&self, client_id: u32) {
        let Some(client) = self.clients.get(&client_id) else {
            return;
        };
        let Some(active) = &self.active_match else {
            self.send_error(client_id, 409, "no active match for snapshot");
            return;
        };
        self.log(&format!(
            "client #{client_id} requested snapshot (tick={})",
            active.battle.tick()
        ));
        let msg = active.build_snapshot_msg(client.match_slot);
        client.sender.send_msg(&msg);
    }

    fn handle_ping(&self, client_id: u32, client_time_ms: u64) {
        let Some(client) = self.clients.get(&client_id) else {
            return;
        };
        let server_tick = self
            .active_match
            .as_ref()
            .map_or(0, |active| active.battle.tick());
        client.sender.send_msg(&ServerMsg::Pong {
            client_time_ms,
            server_tick,
        });
    }

    fn handle_disconnect(&mut self, client_id: u32) -> bool {
        let Some(removed) = self.clients.remove(&client_id) else {
            return self.clients.is_empty();
        };

        if let Some(slot) = removed.lobby_slot {
            if let Some(seat) = self.seats.get_mut(usize::from(slot)) {
                if matches!(
                    seat.occupant,
                    Some(SeatOccupant::Client { client_id: cid, .. }) if cid == client_id
                ) {
                    *seat = SeatEntry::empty(slot);
                }
            }
        }

        if let (Some(slot), Some(active)) = (removed.match_slot, self.active_match.as_mut()) {
            active.clear_client_slot(usize::from(slot));
        }

        self.log(&format!(
            "client #{client_id} ('{}') disconnected (remaining={})",
            removed.name,
            self.clients.len()
        ));

        if self.host_client_id == Some(client_id) {
            self.transfer_host();
        }

        if !self.clients.is_empty() {
            self.broadcast_lobby();
        }

        self.clients.is_empty()
    }

    fn transfer_host(&mut self) {
        // Prefer the lowest-client-id connected non-spectator; fallback to any connected client.
        let next_host = self
            .clients
            .values()
            .filter(|c| c.role != SeatRole::Spectator)
            .min_by_key(|c| c.client_id)
            .or_else(|| self.clients.values().min_by_key(|c| c.client_id))
            .map(|c| c.client_id);

        self.host_client_id = next_host;
        if let Some(new_host_id) = next_host {
            if let Some(host) = self.clients.get(&new_host_id) {
                let effective_slot = if self.active_match.is_some() {
                    host.match_slot
                } else {
                    host.lobby_slot
                };
                self.log(&format!("transferred host to client #{new_host_id}"));
                host.sender.send_msg(&ServerMsg::Welcome {
                    room_id: self.room_id.clone(),
                    client_id: new_host_id,
                    your_slot: effective_slot,
                    is_host: true,
                    config: self.config,
                });
            }
        }
    }

    fn step_active_match(&mut self) {
        let Some(active) = self.active_match.as_mut() else {
            return;
        };
        let step = match active.step_tick() {
            Ok(out) => out,
            Err(err) => {
                self.log(&format!("match step error: {err}"));
                return;
            }
        };

        let round_completed = step.round_completed;

        if step.raw_pings.is_empty() {
            // Fast path: zero pings this tick, encode once and share across all clients.
            let raw = ServerMsg::TickBroadcast(TickFrame {
                tick: step.tick,
                inputs: step.inputs,
                pings: Vec::new(),
                server_checksum: step.server_checksum,
            })
            .encode();
            for client in self.clients.values() {
                client.sender.send_raw(raw.clone());
            }
        } else {
            // Strict per-client team-isolated ping filtering.
            for client in self.clients.values() {
                let filtered = active.filter_pings_for_viewer(client.match_slot, &step.raw_pings);
                let frame = ServerMsg::TickBroadcast(TickFrame {
                    tick: step.tick,
                    inputs: step.inputs.clone(),
                    pings: filtered,
                    server_checksum: step.server_checksum,
                });
                client.sender.send_msg(&frame);
            }
        }

        if round_completed {
            self.persist_active_replay("round_completed");
        }
    }
}

fn infer_room_track(teams: &[Option<u8>], roles: &[SeatRole], delay_ticks: u8) -> TrackId {
    if teams.iter().any(Option::is_some) {
        return TrackId::TeamArena;
    }
    if delay_ticks > 0 {
        return TrackId::HumanAiMixed;
    }
    let all_human = !roles.is_empty() && roles.iter().all(|&r| r == SeatRole::Human);
    if all_human {
        return TrackId::ClassicHuman;
    }
    let all_bots = !roles.is_empty()
        && roles
            .iter()
            .all(|&r| matches!(r, SeatRole::BotBridge | SeatRole::ServerLaika));
    if all_bots {
        return TrackId::CodeBotFfa;
    }
    TrackId::HumanAiMixed
}

/// Spawn a dedicated asynchronous actor task for a single room.
pub fn spawn_room(
    room_id: String,
    generation: u64,
    tick_hz: u32,
    verbose: bool,
    record_replays: bool,
    replay_hub: Option<Arc<ReplayHub>>,
    on_close: RoomCleanupFn,
) -> RoomHandle {
    let (tx, mut rx) = mpsc::unbounded_channel::<RoomCommand>();
    let handle = RoomHandle { generation, tx };

    tokio::spawn(async move {
        let mut state = RoomState::new(
            room_id.clone(),
            tick_hz,
            verbose,
            record_replays,
            replay_hub,
        );
        state.log("room created");

        let mut ticker = time::interval(state.tick_interval);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        // Consume immediate initial tick so first match tick waits one full interval.
        ticker.tick().await;

        loop {
            if state.active_match.is_some() {
                tokio::select! {
                    biased;
                    maybe_cmd = rx.recv() => {
                        let Some(cmd) = maybe_cmd else { break; };
                        let was_in_match = state.active_match.is_some();
                        if dispatch_command(&mut state, cmd) {
                            break;
                        }
                        if !was_in_match && state.active_match.is_some() {
                            ticker.reset();
                        }
                    }
                    _ = ticker.tick() => {
                        state.step_active_match();
                    }
                }
            } else {
                let Some(cmd) = rx.recv().await else {
                    break;
                };
                if dispatch_command(&mut state, cmd) {
                    break;
                }
                if state.active_match.is_some() {
                    ticker.reset();
                }
            }
        }

        state.persist_active_replay("match_end");
        state.log("room closed (empty)");
        on_close(&room_id, generation);
    });

    handle
}

/// Dispatch a single `RoomCommand`. Returns `true` if the room became empty and should close.
fn dispatch_command(state: &mut RoomState, cmd: RoomCommand) -> bool {
    match cmd {
        RoomCommand::Join {
            client_id,
            player_name,
            role,
            preferred_team,
            sender,
        } => {
            state.handle_join(client_id, player_name, role, preferred_team, sender);
            false
        }
        RoomCommand::ConfigureSeat {
            client_id,
            team,
            ready,
        } => {
            state.handle_configure_seat(client_id, team, ready);
            false
        }
        RoomCommand::HostCommand { client_id, action } => {
            state.handle_host_command(client_id, action);
            false
        }
        RoomCommand::InputTick {
            client_id,
            tick,
            input_byte,
            ping,
            client_checksum,
        } => {
            state.handle_input_tick(client_id, tick, input_byte, ping, client_checksum);
            false
        }
        RoomCommand::RequestSnapshot {
            client_id,
            from_tick: _,
        } => {
            state.handle_request_snapshot(client_id);
            false
        }
        RoomCommand::Ping {
            client_id,
            client_time_ms,
        } => {
            state.handle_ping(client_id, client_time_ms);
            false
        }
        RoomCommand::Disconnect { client_id } => state.handle_disconnect(client_id),
    }
}
