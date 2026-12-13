//! Pure-Rust online room & lockstep client state machine (`T6.5` + `T0.5` + `T3` + `T4`).
//!
//! Zero OS/Web/IO dependencies (`#![forbid(unsafe_code)]`, `wasm32`-clean; timestamps passed via `now_ms: f64`):
//! - **`T0.5` strict echo-driven `AutoRoomPlan`**: sends `SetConfig` + `AddBot`s on `Welcome`, waits for
//!   `LobbyUpdate` confirming all expected seats are `occupied`, sends `SetTeams` in actual occupied order,
//!   and waits for `LobbyUpdate` confirming every occupied `seat.team` matches before issuing `StartMatch`
//!   (never degrades silently to FFA on seat/team mismatch).
//! - **`T3` external `SeatRole::BotBridge` skin isolation**: `is_laika_1v1()` returns `true` strictly for
//!   un-teamed 2-tank matches against `SeatRole::ServerLaika` (or `"laika*"`-named seat 1), never applying
//!   Laika's dark-gray palette to `Master4399`, `Sniper`, or external SDK `BotBridge` bots.
//! - **`T4` team chat extension wire protocol**: encodes inputs exclusively via `tank_net::encode_client_input_ext`
//!   with 5-tick cooldown and `tank_core::sanitize_team_msg`, decodes frames via `tank_net::decode_server_msg_ext`,
//!   stores incoming `NetTeamMsg` items in a 32-entry ring buffer, and records `ReplayActionKind::TeamSay` into `.ttrep` v2.
//! - **Bit-exact `tank_server/src/room.rs` simulation & checksum self-healing**: mirrors custom teams,
//!   `mouse_aims`, `BRAWL_CRATE_INTERVAL_TICKS` post-step crate spawns, and automatic `RequestSnapshot` + `StateSnapshot` recovery.

use std::collections::VecDeque;

use tank_core::{
    decode_input as decode_input_byte, encode_input as encode_input_byte, Battle, Hit, MazeOptions,
    Point, RenderSnapshot, RoundPhase, RoundRecorder, SimEvent, TankInput, TtrepReplay,
    BRAWL_CRATE_INTERVAL_TICKS,
};
use tank_net::{
    decode_server_display, decode_state_snapshot_brawl_due, encode_client_input_ext, ClientMsg,
    ExpectedSeatSpec, HostAction, LobbySeat, MatchStartInfo, MouseAimInput, NetTeamMsg,
    RoomConfig, SeatRole, ServerMsg, TickFrame, MAX_PLAYERS,
};

use crate::interpolate::{Interpolator, RenderFrame};

pub const MAX_RECENT_TEAM_MSGS: usize = 32;
pub const TEAM_SAY_COOLDOWN_TICKS: u64 = 5;

const TICK_INTERVAL_MS: f64 = 40.0;
const PING_INTERVAL_MS: f64 = 2000.0;
const SNAPSHOT_REQ_COOLDOWN_TICKS: u64 = 30;
const CHECKSUM_REPORT_INTERVAL_TICKS: u64 = 25;
const MAX_COMPLETED_ONLINE_REPLAYS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetConnState {
    #[default]
    Disconnected,
    Connecting,
    InLobby,
    InMatch,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutoRoomPlan {
    pub config: RoomConfig,
    pub bot_kinds: Vec<u8>,
    /// `None` = pure FFA (sends `SetTeams { len: 0, teams: [0; 8] }` if needed and waits until all occupied seats have `seat.team == None`);
    /// `Some(per_seat)` = target team assignment in occupied-seat order (`Some(0..=7)` team id, `None` encoded as `255u8` solo camp;
    /// waits until `LobbyUpdate` echoes every occupied `seat.team == per_seat[idx]` before sending `StartMatch`).
    pub target_teams: Option<Vec<Option<u8>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NetOutbound {
    Connect { ws_url: String },
    SendBinary(Vec<u8>),
    Disconnect,
}

#[derive(Clone, Debug)]
pub struct CompletedOnlineReplay {
    pub replay: TtrepReplay,
    pub bytes: Vec<u8>,
    pub tag: String,
}

#[derive(Clone, Debug)]
pub struct OnlineStepOutput {
    pub prev_snapshot: RenderSnapshot,
    pub curr_snapshot: RenderSnapshot,
    pub events: Vec<SimEvent>,
    pub inputs: Vec<TankInput>,
    pub team_msgs: Vec<NetTeamMsg>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct AutoPlanExpectation {
    expected_config: RoomConfig,
    config_confirmed: bool,
    expected_host_slot: u8,
    expected_occupied: usize,
    expected_laika_count: usize,
    expected_bridge_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::enum_variant_names)]
enum AutoPlanStage {
    AwaitWelcome(AutoRoomPlan),
    AwaitBotsSeated {
        expect: AutoPlanExpectation,
        target_teams: Option<Vec<Option<u8>>>,
    },
    AwaitTeamsEchoed {
        expect: AutoPlanExpectation,
        expected_teams: Vec<Option<u8>>,
    },
}

pub struct NetClient {
    state: NetConnState,
    ws_url: String,
    room_id: String,
    player_name: String,
    role: SeatRole,
    your_slot: Option<u8>,
    is_host: bool,
    reconnect_token: Option<u128>,
    room_config: RoomConfig,
    seats: Vec<LobbySeat>,
    seat_names: Vec<String>,
    rtt_ms: Option<u32>,
    desync_detected: bool,
    last_error: Option<String>,
    display: tank_core::DisplayBoard,
    recent_team_msgs: VecDeque<NetTeamMsg>,
    pending_say: Option<String>,
    last_say_sent_tick: Option<u64>,
    last_ping_sent_ms: Option<f64>,
    last_snapshot_req_tick: Option<u64>,
    auto_stage: Option<AutoPlanStage>,
    brawl_mode: bool,
    match_seed: u64,
    match_fixed_maze: Option<MazeOptions>,
    next_brawl_crate_tick: Option<u64>,
    battle: Option<Battle>,
    interpolator: Option<Interpolator>,
    interp_elapsed_ms: f64,
    recorder: Option<RoundRecorder>,
    hits_buf: Vec<Hit>,
    /// Keys every seat held on the latest stepped tick. Shown only to formal spectators.
    last_inputs: Vec<TankInput>,
    outbound: Vec<NetOutbound>,
    completed_replays: Vec<CompletedOnlineReplay>,
    /// My portrait file, sent to every room I join (empty when I have none).
    own_portrait: Vec<u8>,
    portrait_events: Vec<PortraitEvent>,
    /// Seat pictures of the current room as the server sent them, kept for replays.
    room_portraits: Vec<Option<std::sync::Arc<[u8]>>>,
}

/// Portrait changes for the screen that shows the room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortraitEvent {
    /// Left or changed room: forget every seat's picture.
    Reset,
    /// The picture of `slot`; empty means none.
    Set { slot: u8, bytes: Vec<u8> },
}

impl Default for NetClient {
    fn default() -> Self {
        Self::new()
    }
}

impl NetClient {
    pub fn new() -> Self {
        Self {
            state: NetConnState::Disconnected,
            ws_url: String::new(),
            room_id: String::new(),
            player_name: String::from("玩家 1"),
            role: SeatRole::Human,
            your_slot: None,
            is_host: false,
            reconnect_token: None,
            room_config: RoomConfig::default(),
            seats: Vec::new(),
            seat_names: Vec::new(),
            rtt_ms: None,
            desync_detected: false,
            last_error: None,
            display: Default::default(),
            recent_team_msgs: VecDeque::with_capacity(MAX_RECENT_TEAM_MSGS),
            pending_say: None,
            last_say_sent_tick: None,
            last_ping_sent_ms: None,
            last_snapshot_req_tick: None,
            auto_stage: None,
            brawl_mode: false,
            match_seed: 0,
            match_fixed_maze: None,
            next_brawl_crate_tick: None,
            battle: None,
            interpolator: None,
            interp_elapsed_ms: 0.0,
            recorder: None,
            hits_buf: Vec::with_capacity(16),
            last_inputs: Vec::new(),
            outbound: Vec::new(),
            completed_replays: Vec::new(),
            own_portrait: Vec::new(),
            portrait_events: Vec::new(),
            room_portraits: Vec::new(),
        }
    }

    /// Sets the picture sent for my seat. In a room it is sent at once.
    pub fn set_own_portrait(&mut self, bytes: Vec<u8>) {
        if bytes == self.own_portrait {
            return;
        }
        self.own_portrait = bytes;
        if matches!(self.state, NetConnState::InLobby | NetConnState::InMatch) {
            let msg = ClientMsg::SetPortrait { bytes: self.own_portrait.clone() };
            self.enqueue_msg(&msg);
        }
    }

    /// As host, sets a server bot seat's picture; the room sends it back to everyone.
    pub fn set_seat_portrait(&mut self, slot: u8, bytes: Vec<u8>) {
        if self.state != NetConnState::Disconnected {
            self.enqueue_msg(&ClientMsg::SetSeatPortrait { slot, bytes });
        }
    }

    fn reset_portraits(&mut self) {
        self.room_portraits.clear();
        self.portrait_events.push(PortraitEvent::Reset);
    }

    pub fn drain_portrait_events(&mut self) -> Vec<PortraitEvent> {
        std::mem::take(&mut self.portrait_events)
    }

    pub fn state(&self) -> NetConnState {
        self.state
    }

    pub fn ws_url(&self) -> &str {
        &self.ws_url
    }

    pub fn room_id(&self) -> &str {
        &self.room_id
    }

    pub fn player_name(&self) -> &str {
        &self.player_name
    }

    pub fn role(&self) -> SeatRole {
        self.role
    }

    pub fn your_slot(&self) -> Option<u8> {
        self.your_slot
    }

    pub fn is_host(&self) -> bool {
        self.is_host
    }

    pub fn reconnect_token(&self) -> Option<u128> {
        self.reconnect_token
    }

    pub fn set_reconnect_token(&mut self, token: Option<u128>) {
        self.reconnect_token = token;
    }

    pub fn has_auto_plan(&self) -> bool {
        self.auto_stage.is_some()
    }

    pub fn room_config(&self) -> RoomConfig {
        self.room_config
    }

    pub fn seats(&self) -> &[LobbySeat] {
        &self.seats
    }

    pub fn seat_names(&self) -> &[String] {
        &self.seat_names
    }

    pub fn rtt_ms(&self) -> Option<u32> {
        self.rtt_ms
    }

    pub fn desync_detected(&self) -> bool {
        self.desync_detected
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn clear_error(&mut self) {
        self.last_error = None;
    }

    /// Presentation only. No Bot observation or simulation reads this data.
    pub fn display(&self) -> &tank_core::DisplayBoard { &self.display }

    /// Puts the colors that bot authors chose in `bot.json` on the snapshots about to be drawn.
    fn sync_seat_palette(&mut self) {
        if self.interpolator.is_none() {
            return;
        }
        let laika = self.is_laika_1v1();
        if let Some(interp) = self.interpolator.as_mut() {
            let palette = crate::assets::author_palette(&self.display, interp.current(), laika);
            interp.set_seat_palette(palette);
        }
    }

    pub fn team_messages_for(&self, team: Option<u8>) -> impl Iterator<Item=&NetTeamMsg> {
        self.recent_team_msgs.iter().filter(move |message| {
            team.is_none_or(|t| self.battle.as_ref().and_then(|b| b.team_of(usize::from(message.from))) == Some(t))
        })
    }

    /// Keys each seat held on the latest tick, for the spectator view only: a player
    /// gets an empty slice, so opponents' keys never reach a seated player's screen.
    pub fn spectator_inputs(&self) -> &[TankInput] {
        if self.role == SeatRole::Spectator { &self.last_inputs } else { &[] }
    }

    /// Current simulation tick, or 0 before a match starts.
    pub fn current_tick(&self) -> u64 {
        self.battle.as_ref().map_or(0, Battle::tick)
    }

    pub fn recent_team_msgs(&self) -> &VecDeque<NetTeamMsg> {
        &self.recent_team_msgs
    }

    /// `T3` Iron Law: returns `true` ONLY for un-teamed 2-tank 1v1 matches where slot 1 is
    /// `SeatRole::ServerLaika` (or named `"laika*"` case-insensitively). External `SeatRole::BotBridge`
    /// bots (`Master4399`, `Sniper`, community SDK bots) strictly return `false`.
    pub fn is_laika_1v1(&self) -> bool {
        let occupied: Vec<&LobbySeat> = self.seats.iter().filter(|s| s.occupied).collect();
        let tank_count = if let Some(battle) = &self.battle {
            battle.tanks().len()
        } else {
            occupied.len()
        };
        if tank_count != 2 {
            return false;
        }
        if self.room_config.team_2v2
            || occupied.iter().any(|s| s.team.is_some())
            || self
                .battle
                .as_ref()
                .is_some_and(|b| b.is_team_2v2() || b.custom_teams().is_some())
        {
            return false;
        }

        let seat1 = self
            .seats
            .iter()
            .find(|s| s.occupied && s.slot == 1)
            .or_else(|| occupied.get(1).copied());

        // The seat's role is the truth; a name only stands in when no seat is known,
        // and then only the names the game itself gives Laika count.
        if let Some(seat) = seat1 {
            seat.role == SeatRole::ServerLaika
        } else {
            self.seat_names
                .get(1)
                .is_some_and(|name| crate::assets::is_builtin_laika_name(name))
        }
    }

    pub fn human_slot_mask(&self) -> u16 {
        if self.role == SeatRole::Human {
            if let Some(slot) = self.your_slot {
                if slot < 16 {
                    return 1u16 << slot;
                }
            }
        }
        0
    }

    pub fn brawl_enabled(&self) -> bool {
        if self.state == NetConnState::InMatch {
            self.brawl_mode
        } else {
            self.room_config.brawl_mode
        }
    }

    pub fn connect(
        &mut self,
        ws_url: &str,
        room_id: &str,
        player_name: &str,
        role: SeatRole,
        auto_plan: Option<AutoRoomPlan>,
    ) {
        self.flush_active_recorder(1);
        if self.state != NetConnState::Disconnected {
            self.outbound.push(NetOutbound::Disconnect);
        }

        let clean_url = ws_url.trim().to_string();
        let clean_room = {
            let t = room_id.trim();
            if t.is_empty() {
                String::from("4399")
            } else {
                t.to_string()
            }
        };
        let clean_name = {
            let t = player_name.trim();
            if t.is_empty() {
                String::from("玩家 1")
            } else {
                t.chars().take(32).collect()
            }
        };

        if (!self.ws_url.is_empty() && self.ws_url != clean_url)
            || (!self.room_id.is_empty() && self.room_id != clean_room)
            || self.role != role
            || auto_plan.is_some()
        {
            self.reconnect_token = None;
        }

        self.ws_url = clean_url.clone();
        self.room_id = clean_room;
        self.player_name = clean_name;
        self.role = role;
        self.state = NetConnState::Connecting;
        self.your_slot = None;
        self.is_host = false;
        self.seats.clear();
        self.seat_names.clear();
        self.rtt_ms = None;
        self.desync_detected = false;
        self.last_error = None;
        self.display = Default::default();
        self.last_inputs.clear();
        self.recent_team_msgs.clear();
        self.pending_say = None;
        self.last_say_sent_tick = None;
        self.last_ping_sent_ms = None;
        self.last_snapshot_req_tick = None;
        self.auto_stage = auto_plan.map(AutoPlanStage::AwaitWelcome);
        self.brawl_mode = false;
        self.next_brawl_crate_tick = None;
        self.battle = None;
        self.interpolator = None;
        self.interp_elapsed_ms = 0.0;
        self.recorder = None;
        self.reset_portraits();

        self.outbound.push(NetOutbound::Connect { ws_url: clean_url });
    }

    pub fn disconnect(&mut self) {
        self.flush_active_recorder(1);
        if self.state != NetConnState::Disconnected {
            self.outbound.push(NetOutbound::Disconnect);
        }
        self.state = NetConnState::Disconnected;
        self.reconnect_token = None;
        self.your_slot = None;
        self.is_host = false;
        self.seats.clear();
        self.seat_names.clear();
        self.desync_detected = false;
        self.display = Default::default();
        self.last_inputs.clear();
        self.recent_team_msgs.clear();
        self.pending_say = None;
        self.last_say_sent_tick = None;
        self.last_ping_sent_ms = None;
        self.last_snapshot_req_tick = None;
        self.auto_stage = None;
        self.next_brawl_crate_tick = None;
        self.battle = None;
        self.interpolator = None;
        self.interp_elapsed_ms = 0.0;
        self.recorder = None;
        self.reset_portraits();
    }

    pub fn on_ws_open(&mut self) {
        let join = ClientMsg::JoinRoom {
            room_id: self.room_id.clone(),
            player_name: self.player_name.clone(),
            role: self.role,
            reconnect_token: self.reconnect_token,
        };
        self.enqueue_msg(&join);
    }

    pub fn on_ws_binary(
        &mut self,
        bytes: &[u8],
        now_ms: f64,
    ) -> Result<Vec<OnlineStepOutput>, String> {
        let snap_brawl_due = decode_state_snapshot_brawl_due(bytes);
        let (msg, mouse_aims, team_msgs, own_receipt, display) =
            decode_server_display(bytes).map_err(|e| format!("网络消息解码失败: {e}"))?;

        let mut outputs = Vec::new();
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
                self.display = Default::default();
        self.last_inputs.clear();
                self.recent_team_msgs.clear();
                self.pending_say = None;
                self.last_say_sent_tick = None;
                self.state = NetConnState::InLobby;
                // A second connection can reach a live match before its old socket has
                // closed. The temporary spectator token must not replace a player credential.
                if your_slot.is_some() || self.role == SeatRole::Spectator
                    || self.reconnect_token.is_none() || self.room_id != room_id
                {
                    self.reconnect_token = Some(reconnect_token);
                }
                self.your_slot = your_slot;
                self.is_host = is_host;
                self.room_id = room_id;
                self.room_config = config;
                self.brawl_mode = config.brawl_mode;
                self.sync_seats(seats);
                // Also tells the server that this client can show other players' pictures.
                self.reset_portraits();
                let msg = ClientMsg::SetPortrait {
                    bytes: if self.role == SeatRole::Human { self.own_portrait.clone() } else { Vec::new() },
                };
                self.enqueue_msg(&msg);
                self.handle_auto_plan_on_welcome();
            }
            ServerMsg::LobbyUpdate {
                host_slot,
                config,
                seats,
            } => {
                self.room_config = config;
                if self.state==NetConnState::InMatch {
                    if let Some(b)=self.battle.as_mut().filter(|b| b.next_mode()!=config.mode) {
                        b.queue_mode(config.mode,self.match_seed);
                        if let Some(rec)=self.recorder.as_mut() {rec.record_next_mode(config.mode,self.match_seed);}
                    }
                } else {
                    self.state = NetConnState::InLobby;
                    self.brawl_mode = config.brawl_mode;
                }
                if let Some(h_slot) = host_slot {
                    self.is_host = self.your_slot == Some(h_slot);
                } else if self.your_slot.is_some() {
                    self.is_host = false;
                }
                self.sync_seats(seats);
                self.handle_auto_plan_on_lobby_update();
            }
            ServerMsg::MatchStart(info) => {
                self.handle_match_start(info)?;
            }
            ServerMsg::TickBroadcast(frame) => {
                if let Some(step_out) =
                    self.handle_tick_broadcast(frame, &mouse_aims, team_msgs, own_receipt, &display)?
                {
                    outputs.push(step_out);
                }
            }
            ServerMsg::StateSnapshot { tick, state_bytes } => {
                self.handle_state_snapshot(tick, &state_bytes, snap_brawl_due, &display)?;
            }
            ServerMsg::Pong {
                client_time_ms,
                server_tick: _,
            } => {
                if now_ms.is_finite() && now_ms >= 0.0 {
                    let now_u64 = now_ms.round().max(0.0) as u64;
                    if now_u64 >= client_time_ms {
                        self.rtt_ms = Some((now_u64 - client_time_ms).min(60_000) as u32);
                    }
                }
            }
            ServerMsg::Portrait { slot, bytes } => {
                let i = usize::from(slot);
                if i < tank_core::MAX_TANKS {
                    if self.room_portraits.len() <= i {
                        self.room_portraits.resize(i + 1, None);
                    }
                    self.room_portraits[i] = (!bytes.is_empty()).then(|| std::sync::Arc::from(bytes.as_slice()));
                }
                self.portrait_events.push(PortraitEvent::Set { slot, bytes });
            }
            ServerMsg::Error { code, message } => {
                if self.state == NetConnState::Connecting {
                    self.reconnect_token = None;
                }
                self.auto_stage = None;
                self.last_error = Some(format!("[{code}] {message}"));
            }
        }

        Ok(outputs)
    }

    pub fn on_ws_closed(&mut self, reason: &str) {
        self.flush_active_recorder(1);
        self.state = NetConnState::Disconnected;
        self.auto_stage = None;
        self.desync_detected = false;
        self.display = Default::default();
        self.last_inputs.clear();
        self.recent_team_msgs.clear();
        self.pending_say = None;
        self.last_say_sent_tick = None;
        self.last_ping_sent_ms = None;
        self.last_snapshot_req_tick = None;
        self.next_brawl_crate_tick = None;
        self.battle = None;
        self.interpolator = None;
        self.interp_elapsed_ms = 0.0;
        self.recorder = None;
        self.reset_portraits();

        let trimmed = reason.trim();
        if !trimmed.is_empty() {
            self.last_error = Some(trimmed.to_string());
        }
    }

    /// Cancel unsampled human fire edges immediately, unlike an ordinary all-keys-up sample.
    pub fn reset_human_input(&mut self) {
        if self.state != NetConnState::InMatch
            || self.role != SeatRole::Human
            || self.your_slot.is_none()
        {
            return;
        }
        if let Some(battle) = &self.battle {
            let msg = ClientMsg::ResetHumanInput { tick: battle.tick() };
            self.outbound.push(NetOutbound::SendBinary(msg.encode()));
        }
    }

    pub fn send_human_input(&mut self, input_byte: u8, mouse: Option<MouseAimInput>) {
        self.send_local_input(decode_input_byte(input_byte), mouse);
    }

    pub fn send_local_input(&mut self, input: TankInput, mouse: Option<MouseAimInput>) {
        if self.state != NetConnState::InMatch
            || self.your_slot.is_none()
            || self.role == SeatRole::Spectator
        {
            return;
        }
        let (target_tick, client_checksum) = {
            let Some(battle) = &self.battle else {
                return;
            };
            let t = battle.tick();
            let cs = (t > 0 && t % CHECKSUM_REPORT_INTERVAL_TICKS == 0)
                .then(|| battle.state_checksum());
            (t, cs)
        };
        let input_byte = encode_input_byte(input);

        let can_send_say = self.last_say_sent_tick.is_none_or(|prev| {
            target_tick >= prev.saturating_add(TEAM_SAY_COOLDOWN_TICKS)
        });
        let say = if can_send_say {
            let taken = self.pending_say.take();
            if taken.is_some() { self.last_say_sent_tick = Some(target_tick); }
            taken
        } else {
            None
        };

        let wire = encode_client_input_ext(
            target_tick,
            input_byte,
            client_checksum,
            mouse,
            say.as_deref(),
        );
        self.outbound.push(NetOutbound::SendBinary(wire));
    }

    pub fn queue_team_say(&mut self, text: &str) -> bool {
        if self.role != SeatRole::BotBridge || self.your_slot.is_none() || self.state != NetConnState::InMatch {
            return false;
        }
        let Some(clean) = tank_core::sanitize_team_msg(text) else {
            return false;
        };
        if let (Some(battle), Some(prev_tick)) = (&self.battle, self.last_say_sent_tick) {
            if battle.tick() < prev_tick.saturating_add(TEAM_SAY_COOLDOWN_TICKS) {
                return false;
            }
        }
        self.pending_say = Some(clean);
        true
    }

    pub fn tick_ping(&mut self, now_ms: f64) {
        if !matches!(self.state, NetConnState::InLobby | NetConnState::InMatch)
            || !now_ms.is_finite()
            || now_ms < 0.0
        {
            return;
        }
        if self
            .last_ping_sent_ms
            .is_none_or(|last| now_ms - last >= PING_INTERVAL_MS)
        {
            self.last_ping_sent_ms = Some(now_ms);
            let client_time_ms = now_ms.round().max(0.0) as u64;
            self.enqueue_msg(&ClientMsg::Ping { client_time_ms });
        }
    }

    pub fn set_ready(&mut self, ready: bool) {
        if self.state == NetConnState::InLobby {
            self.enqueue_msg(&ClientMsg::SetReady { ready });
        }
    }

    pub fn host_set_config(&mut self, cfg: RoomConfig) {
        if self.is_host {
            self.enqueue_host_action(HostAction::SetConfig(cfg));
        }
    }

    pub fn host_add_bot(&mut self, bot_kind: u8) {
        if self.is_host {
            self.enqueue_host_action(HostAction::AddBot { bot_kind });
        }
    }

    pub fn host_remove_bot(&mut self) {
        if self.is_host {
            self.enqueue_host_action(HostAction::RemoveLaika);
        }
    }

    pub fn host_set_teams_for_occupied(&mut self, teams: &[Option<u8>]) -> Result<(), String> {
        if !self.is_host {
            let err = String::from("只有房主可以调整队伍编排");
            self.last_error = Some(err.clone());
            return Err(err);
        }
        if self.state == NetConnState::InMatch {
            let err = String::from("对局进行中无法修改队伍编排");
            self.last_error = Some(err.clone());
            return Err(err);
        }
        if teams.is_empty() || teams.iter().all(Option::is_none) {
            self.enqueue_host_action(HostAction::SetTeams {
                len: 0,
                teams: [0u8; 8],
            });
            return Ok(());
        }
        if teams.len() > 8 {
            let err = String::from("队伍编排人数不能超过 8 人");
            self.last_error = Some(err.clone());
            return Err(err);
        }
        let occ = self.occupied_count();
        if occ != teams.len() {
            let err = format!(
                "队伍表人数（{}）与当前在座人数（{}）不一致，已阻止提交",
                teams.len(),
                occ
            );
            self.last_error = Some(err.clone());
            return Err(err);
        }
        if teams.iter().flatten().any(|&t| t > 7) {
            let err = String::from("队伍编号超出 0..=7 范围");
            self.last_error = Some(err.clone());
            return Err(err);
        }
        let mut wire = [0u8; 8];
        for (idx, &entry) in teams.iter().enumerate() {
            wire[idx] = entry.unwrap_or(255);
        }
        self.enqueue_host_action(HostAction::SetTeams {
            len: teams.len() as u8,
            teams: wire,
        });
        Ok(())
    }

    pub fn build_expected_seats(&self) -> (u8, [ExpectedSeatSpec; MAX_PLAYERS]) {
        let mut specs: Vec<ExpectedSeatSpec> = self
            .seats
            .iter()
            .filter(|s| s.occupied && s.role != SeatRole::Spectator)
            .map(|s| ExpectedSeatSpec {
                slot: s.slot,
                role: s.role,
                team: s.team,
            })
            .collect();
        specs.sort_by_key(|s| s.slot);
        specs.truncate(MAX_PLAYERS);
        let expected_len = specs.len() as u8;
        let mut expected_seats = [ExpectedSeatSpec::default(); MAX_PLAYERS];
        for (dst, src) in expected_seats.iter_mut().zip(specs) {
            *dst = src;
        }
        (expected_len, expected_seats)
    }

    pub fn host_start_match(&mut self) -> Result<(), String> {
        self.host_request_start_match(None)
    }

    pub fn host_request_start_match(
        &mut self,
        expected_occupied_teams: Option<&[Option<u8>]>,
    ) -> Result<(), String> {
        if !self.is_host {
            let err = String::from("只有房主可以开始对局");
            self.last_error = Some(err.clone());
            return Err(err);
        }
        let occ_seats: Vec<&LobbySeat> = self
            .seats
            .iter()
            .filter(|s| s.occupied && s.role != SeatRole::Spectator)
            .collect();

        if let Some(expected) = expected_occupied_teams {
            if !(2..=MAX_PLAYERS).contains(&expected.len()) {
                let err = String::from("参战人数必须在 2..=8 人之间");
                self.last_error = Some(err.clone());
                return Err(err);
            }
            let echoed_matches = occ_seats.len() == expected.len()
                && occ_seats
                    .iter()
                    .zip(expected.iter())
                    .all(|(seat, &exp)| seat.team == exp);
            if !echoed_matches {
                let err = String::from(
                    "座位或队伍表尚未与服务器确认同步，已阻止开局（防止静默变混战）",
                );
                self.last_error = Some(err.clone());
                return Err(err);
            }
            if expected.iter().any(Option::is_some) && count_distinct_camps(expected) < 2 {
                let err = String::from("组队模式至少需要 2 个不同阵营才能开局");
                self.last_error = Some(err.clone());
                return Err(err);
            }
        } else {
            if occ_seats.is_empty() {
                let err = String::from("房间内至少需要 1 名在座玩家才能开始对局");
                self.last_error = Some(err.clone());
                return Err(err);
            }
            if occ_seats.len() == 1 && occ_seats[0].team.is_some() {
                let err = String::from("组队模式至少需要 2 名在座席位与 2 个不同阵营才能开局");
                self.last_error = Some(err.clone());
                return Err(err);
            }
            if occ_seats.len() >= 2 {
                let current_teams: Vec<Option<u8>> = occ_seats.iter().map(|s| s.team).collect();
                if current_teams.iter().any(Option::is_some)
                    && count_distinct_camps(&current_teams) < 2
                {
                    let err = String::from("组队模式至少需要 2 个不同阵营才能开局");
                    self.last_error = Some(err.clone());
                    return Err(err);
                }
            }
        }

        self.enqueue_checked_start_match(None);
        Ok(())
    }

    pub fn host_restart_round(&mut self) {
        if self.is_host {
            self.enqueue_host_action(HostAction::RestartRound);
        }
    }

    pub fn request_snapshot_sync(&mut self) {
        let from_tick = self.battle.as_ref().map_or(0, Battle::tick);
        self.last_snapshot_req_tick = Some(from_tick);
        self.enqueue_msg(&ClientMsg::RequestSnapshot { from_tick });
    }

    pub fn battle(&self) -> Option<&Battle> {
        self.battle.as_ref()
    }

    pub fn snapshot(&self) -> Option<&RenderSnapshot> {
        self.interpolator.as_ref().map(Interpolator::current)
    }

    pub fn render_frame(&self, alpha: f32) -> Option<RenderFrame<'_>> {
        self.interpolator
            .as_ref()
            .map(|interp| interp.frame_f32(alpha))
    }

    pub fn advance_interpolation_ms(&mut self, dt_ms: f64) -> f32 {
        if dt_ms.is_finite() && dt_ms > 0.0 {
            self.interp_elapsed_ms = (self.interp_elapsed_ms + dt_ms).min(TICK_INTERVAL_MS);
        }
        ((self.interp_elapsed_ms / TICK_INTERVAL_MS) as f32).clamp(0.0, 1.0)
    }

    pub fn drain_outbound(&mut self) -> Vec<NetOutbound> {
        std::mem::take(&mut self.outbound)
    }

    pub fn drain_completed_replays(&mut self) -> Vec<CompletedOnlineReplay> {
        std::mem::take(&mut self.completed_replays)
    }

    /// Seals an in-progress online `.ttrep` v2 replay when `recorded_ticks >= 25` for browser
    /// `pagehide` / `beforeunload` / `visibilitychange` persistence, re-arming `self.recorder`
    /// at the current battle state so repeated unload hooks never duplicate uploads.
    pub fn flush_partial_replay_for_unload(&mut self) -> Option<(String, Vec<u8>)> {
        let has_enough = self
            .recorder
            .as_ref()
            .is_some_and(|rec| rec.total_ticks() >= 25);
        if !has_enough {
            return None;
        }
        let rec = self.recorder.take()?;
        let mut replay = rec.build_replay(25)?;
        replay.portraits = crate::portraits::replay_portrait_files(&self.room_portraits, usize::from(replay.tank_count));
        let bytes = replay.encode().ok()?;
        if let Some(ref b) = self.battle {
            let names = self.recorder_names_for_battle(b);
            self.recorder = Some(RoundRecorder::start(
                b,
                self.match_seed,
                self.match_fixed_maze,
                names,
            ));
            if let Some(rec) = &mut self.recorder { rec.record_display_anchor(&self.display, b.tick()); }
        }
        Some(("online_partial".to_string(), bytes))
    }

    fn enqueue_msg(&mut self, msg: &ClientMsg) {
        self.outbound.push(NetOutbound::SendBinary(msg.encode()));
    }

    fn enqueue_host_action(&mut self, action: HostAction) {
        self.enqueue_msg(&ClientMsg::HostCommand(action));
    }

    fn enqueue_checked_start_match(&mut self, seed: Option<u64>) {
        let (expected_len, expected_seats) = self.build_expected_seats();
        self.enqueue_host_action(HostAction::StartMatchChecked {
            seed,
            expected_len,
            expected_seats,
        });
    }

    fn occupied_count(&self) -> usize {
        self.seats
            .iter()
            .filter(|s| s.occupied && s.role != SeatRole::Spectator)
            .count()
    }

    fn sync_seats(&mut self, seats: Vec<LobbySeat>) {
        if self.state != NetConnState::InMatch {
            self.seat_names = seats
                .iter()
                .filter(|s| s.occupied)
                .map(|s| s.name.clone())
                .collect();
        }
        self.seats = seats;
    }

    fn handle_auto_plan_on_welcome(&mut self) {
        let Some(AutoPlanStage::AwaitWelcome(plan)) = self.auto_stage.take() else {
            return;
        };
        if !self.is_host {
            self.last_error = Some(String::from(
                "当前房间已有其他房主，无法自动编排 AI 与队伍",
            ));
            return;
        }
        let Some(host_slot) = self.your_slot.filter(|_| self.role == SeatRole::Human) else {
            self.last_error = Some(String::from("房主座位异常，已取消自动开局"));
            return;
        };

        let playable_occ: Vec<&LobbySeat> = self
            .seats
            .iter()
            .filter(|s| s.occupied && s.role != SeatRole::Spectator)
            .collect();
        if playable_occ.len() != 1
            || playable_occ[0].slot != host_slot
            || playable_occ[0].role != SeatRole::Human
        {
            self.last_error = Some(String::from(
                "房间座位变化（有其他玩家加入或替换 Bot），已取消自动开局",
            ));
            return;
        }

        let expected_occupied = 1 + plan.bot_kinds.len();
        if expected_occupied > MAX_PLAYERS {
            self.last_error = Some(String::from(
                "自动建房总席位数超过 8 人上限，已阻止开局",
            ));
            return;
        }

        let expected_laika_count = plan.bot_kinds.iter().filter(|&&k| k == 0).count();
        let expected_bridge_count = plan.bot_kinds.iter().filter(|&&k| k != 0).count();
        let expect = AutoPlanExpectation {
            expected_config: plan.config,
            config_confirmed: self.room_config == plan.config,
            expected_host_slot: host_slot,
            expected_occupied,
            expected_laika_count,
            expected_bridge_count,
        };

        self.enqueue_host_action(HostAction::SetConfig(plan.config));
        for &bot_kind in &plan.bot_kinds {
            self.enqueue_host_action(HostAction::AddBot { bot_kind });
        }

        if plan.bot_kinds.is_empty() && expect.config_confirmed {
            self.advance_auto_plan_after_bots_seated(expect, plan.target_teams);
        } else {
            self.auto_stage = Some(AutoPlanStage::AwaitBotsSeated {
                expect,
                target_teams: plan.target_teams,
            });
        }
    }

    fn verify_auto_plan_lobby(
        &mut self,
        expect: &mut AutoPlanExpectation,
        require_all_seated: bool,
    ) -> bool {
        if self.room_config == expect.expected_config {
            expect.config_confirmed = true;
        } else if expect.config_confirmed {
            self.last_error = Some(String::from("房间规则已被改动，已取消自动开局"));
            return false;
        }

        let playable_occ: Vec<&LobbySeat> = self
            .seats
            .iter()
            .filter(|s| s.occupied && s.role != SeatRole::Spectator)
            .collect();
        let mut human_count = 0usize;
        let mut host_human_present = false;
        let mut laika_count = 0usize;
        let mut bridge_count = 0usize;
        for seat in &playable_occ {
            match seat.role {
                SeatRole::Human => {
                    human_count += 1;
                    if seat.slot == expect.expected_host_slot {
                        host_human_present = true;
                    }
                }
                SeatRole::ServerLaika => laika_count += 1,
                SeatRole::BotBridge => bridge_count += 1,
                SeatRole::Spectator => {}
            }
        }

        if human_count != 1
            || !host_human_present
            || laika_count > expect.expected_laika_count
            || bridge_count > expect.expected_bridge_count
            || playable_occ.len() > expect.expected_occupied
        {
            self.last_error = Some(String::from(
                "房间座位变化（有其他玩家加入或替换 Bot），已取消自动开局",
            ));
            return false;
        }

        if require_all_seated {
            if playable_occ.len() != expect.expected_occupied
                || laika_count != expect.expected_laika_count
                || bridge_count != expect.expected_bridge_count
            {
                self.last_error = Some(String::from(
                    "房间座位变化（有其他玩家加入或替换 Bot），已取消自动开局",
                ));
                return false;
            }
            if self.room_config != expect.expected_config {
                self.last_error = Some(String::from("房间规则已被改动，已取消自动开局"));
                return false;
            }
            expect.config_confirmed = true;
        }

        true
    }

    fn handle_auto_plan_on_lobby_update(&mut self) {
        let Some(stage) = self.auto_stage.take() else {
            return;
        };
        if !self.is_host {
            self.last_error = Some(String::from("房主权限已变更，自动开局已取消"));
            return;
        }

        match stage {
            AutoPlanStage::AwaitWelcome(plan) => {
                self.auto_stage = Some(AutoPlanStage::AwaitWelcome(plan));
            }
            AutoPlanStage::AwaitBotsSeated {
                mut expect,
                target_teams,
            } => {
                if !self.verify_auto_plan_lobby(&mut expect, false) {
                    return;
                }
                let occ = self.occupied_count();
                if occ < expect.expected_occupied
                    || (expect.expected_occupied == 1 && !expect.config_confirmed)
                {
                    // Still waiting for remaining `AddBot` (or initial `SetConfig`) echoes from server.
                    self.auto_stage = Some(AutoPlanStage::AwaitBotsSeated {
                        expect,
                        target_teams,
                    });
                } else {
                    if !self.verify_auto_plan_lobby(&mut expect, true) {
                        return;
                    }
                    self.advance_auto_plan_after_bots_seated(expect, target_teams);
                }
            }
            AutoPlanStage::AwaitTeamsEchoed {
                mut expect,
                expected_teams,
            } => {
                if !self.verify_auto_plan_lobby(&mut expect, true) {
                    return;
                }
                let occ_seats: Vec<&LobbySeat> = self
                    .seats
                    .iter()
                    .filter(|s| s.occupied && s.role != SeatRole::Spectator)
                    .collect();
                if occ_seats.len() != expect.expected_occupied {
                    self.last_error = Some(String::from(
                        "房间座位变化（有其他玩家加入或替换 Bot），已取消自动开局",
                    ));
                    return;
                }
                let all_matched = occ_seats
                    .iter()
                    .zip(expected_teams.iter())
                    .all(|(seat, &exp)| seat.team == exp);
                if all_matched {
                    self.enqueue_checked_start_match(None);
                } else {
                    // Wait for the server's `SetTeams` LobbyUpdate echo.
                    self.auto_stage = Some(AutoPlanStage::AwaitTeamsEchoed {
                        expect,
                        expected_teams,
                    });
                }
            }
        }
    }

    fn advance_auto_plan_after_bots_seated(
        &mut self,
        expect: AutoPlanExpectation,
        target_teams: Option<Vec<Option<u8>>>,
    ) {
        let expected_occupied = expect.expected_occupied;
        let occ_seats: Vec<&LobbySeat> = self
            .seats
            .iter()
            .filter(|s| s.occupied && s.role != SeatRole::Spectator)
            .collect();
        match target_teams {
            Some(per_seat) => {
                if per_seat.len() != expected_occupied || occ_seats.len() != expected_occupied {
                    self.last_error = Some(String::from(
                        "队伍表人数与在座人数不一致，已阻止开局以免退化为混战",
                    ));
                    return;
                }
                if per_seat.len() < 2 || per_seat.iter().flatten().any(|&t| t > 7) {
                    self.last_error = Some(String::from("队伍配置参数非法，已阻止自动开局"));
                    return;
                }
                if count_distinct_camps(&per_seat) < 2 {
                    self.last_error =
                        Some(String::from("组队模式至少需要 2 个不同阵营才能开局"));
                    return;
                }
                let mut wire = [0u8; 8];
                for (idx, &entry) in per_seat.iter().take(8).enumerate() {
                    wire[idx] = entry.unwrap_or(255);
                }
                self.enqueue_host_action(HostAction::SetTeams {
                    len: expected_occupied as u8,
                    teams: wire,
                });
                self.auto_stage = Some(AutoPlanStage::AwaitTeamsEchoed {
                    expect,
                    expected_teams: per_seat,
                });
            }
            None => {
                if occ_seats.len() != expected_occupied {
                    self.last_error = Some(String::from(
                        "在座人数与自动建房预期不一致，已阻止自动开局",
                    ));
                    return;
                }
                if occ_seats.iter().any(|s| s.team.is_some()) {
                    self.enqueue_host_action(HostAction::SetTeams {
                        len: 0,
                        teams: [0u8; 8],
                    });
                    self.auto_stage = Some(AutoPlanStage::AwaitTeamsEchoed {
                        expect,
                        expected_teams: vec![None; expected_occupied],
                    });
                } else {
                    self.enqueue_checked_start_match(None);
                }
            }
        }
    }

    fn handle_match_start(&mut self, info: MatchStartInfo) -> Result<(), String> {
        self.flush_active_recorder(1);
        self.auto_stage = None;
        self.display = Default::default();
        self.last_inputs.clear();
        self.recent_team_msgs.clear();
        self.pending_say = None;
        self.last_say_sent_tick = None;

        let tank_count = usize::from(info.tank_count);
        let mut battle = Battle::new_configured_round(
            tank_count,
            info.options,
            info.fixed_maze,
            info.seed,
            info.spread_spawns,
            info.team_2v2,
        )
        .map_err(|e| format!("创建联机对局失败: {e}"))?;

        // Mirror `room.rs:1436-1487` custom-team assignment from echoed occupied seats.
        let occ_seats: Vec<&LobbySeat> = self
            .seats
            .iter()
            .filter(|s| s.occupied)
            .take(tank_count)
            .collect();
        if occ_seats.len() == tank_count && occ_seats.iter().any(|s| s.team.is_some()) {
            if let Some(teams_vec) = resolve_room_custom_teams(&occ_seats) {
                battle
                    .set_custom_teams(&teams_vec)
                    .map_err(|e| format!("应用联机队伍配置失败: {e}"))?;
            }
        }

        self.state = NetConnState::InMatch;
        self.your_slot = info.your_slot;
        battle.start_mode(info.mode,info.seed,0);
        self.seat_names = info.seat_names.clone();
        self.brawl_mode = info.brawl_mode;
        self.match_seed = info.seed;
        self.match_fixed_maze = info.fixed_maze;
        self.next_brawl_crate_tick = None;
        self.desync_detected = false;
        self.last_snapshot_req_tick = None;
        self.last_say_sent_tick = None;
        self.pending_say = None;
        self.interp_elapsed_ms = 0.0;

        let interp = Interpolator::new(&battle);
        let recorder =
            RoundRecorder::start(&battle, info.seed, info.fixed_maze, info.seat_names);
        self.interpolator = Some(interp);
        self.recorder = Some(recorder);
        self.battle = Some(battle);
        Ok(())
    }

    fn handle_tick_broadcast(
        &mut self,
        frame: TickFrame,
        mouse_aims: &[Option<MouseAimInput>],
        team_msgs: Vec<NetTeamMsg>,
        own_receipt: Option<NetTeamMsg>,
        display: &[tank_core::DisplayEvent],
    ) -> Result<Option<OnlineStepOutput>, String> {
        let Some(battle) = self.battle.as_mut() else {
            return Ok(None);
        };

        let current_tick = battle.tick();
        if frame.tick <= current_tick {
            return Ok(None);
        }
        if frame.tick != current_tick + 1 {
            self.desync_detected = true;
            if self.last_snapshot_req_tick.is_none_or(|last| {
                frame.tick >= last.saturating_add(SNAPSHOT_REQ_COOLDOWN_TICKS)
            }) {
                self.last_snapshot_req_tick = Some(frame.tick);
                let req = ClientMsg::RequestSnapshot {
                    from_tick: current_tick,
                };
                self.outbound.push(NetOutbound::SendBinary(req.encode()));
            }
            return Ok(None);
        }

        let prev_snapshot = battle.snapshot();
        let prev_round = battle.round_number();

        // 1. Record incoming team messages BEFORE `record_tick_inputs` so replay 0-based tick matches.
        if let Some(msg) = own_receipt.filter(|m| Some(m.from)==self.your_slot && m.tick==frame.tick) {
            if let Some(rec) = &mut self.recorder { rec.record_team_say(usize::from(msg.from), &msg.text); }
        }
        for msg in &team_msgs {
            if let Some(rec) = self.recorder.as_mut() {
                rec.record_team_say(usize::from(msg.from), &msg.text);
            }
            while self.recent_team_msgs.len() >= MAX_RECENT_TEAM_MSGS {
                self.recent_team_msgs.pop_front();
            }
            self.recent_team_msgs.push_back(msg.clone());
        }

        // 2. Apply authoritative per-slot mouse / remote aims (`room.rs:1742-1762`).
        let tank_count = battle.tanks().len();
        for slot in 0..tank_count {
            match mouse_aims.get(slot).copied().flatten() {
                Some(m) if m.mode == 1 && m.x.is_finite() && m.y.is_finite() => {
                    let p = Point::new(f64::from(m.x), f64::from(m.y));
                    battle.set_mouse_aim(slot, Some(p));
                    battle.set_remote_aim(slot, Some(p));
                    if let Some(rec) = self.recorder.as_mut() {
                        rec.record_mouse_aim(slot, 1, m.x, m.y);
                    }
                }
                Some(m) if m.mode == 2 && m.x.is_finite() && m.y.is_finite() => {
                    let p = Point::new(f64::from(m.x), f64::from(m.y));
                    battle.set_mouse_aim(slot, None);
                    battle.set_remote_aim(slot, Some(p));
                    if let Some(rec) = self.recorder.as_mut() {
                        rec.record_mouse_aim(slot, 2, m.x, m.y);
                    }
                }
                _ => {
                    battle.set_mouse_aim(slot, None);
                    battle.set_remote_aim(slot, None);
                    if let Some(rec) = self.recorder.as_mut() {
                        rec.record_mouse_aim(slot, 0, 0.0, 0.0);
                    }
                }
            }
        }

        // 3. Decode 5-bit inputs and step authoritative simulation.
        let mut inputs = Vec::with_capacity(tank_count);
        for slot in 0..tank_count {
            let b = frame.inputs.get(slot).copied().unwrap_or(0);
            inputs.push(decode_input_byte(b));
        }
        let new_tick = battle
            .step_into(&inputs, &mut self.hits_buf)
            .map_err(|e| format!("联机模拟步进错误: {e}"))?;
        if let Some(rec) = self.recorder.as_mut() {
            rec.record_tick_inputs(&frame.inputs);
        }
        self.last_inputs.clone_from(&inputs);
        // 4. Handle round transitions & post-step `brawl_mode` extra crate cadence (`room.rs:1851-1885`).
        let round_changed = battle.round_number() != prev_round;
        if round_changed {
            self.recent_team_msgs.clear();
            self.display.clear_round();
            self.pending_say = None;
        }
        for ev in display {
            if !self.display.snapshot(new_tick).contains(ev) {
                self.display.apply(new_tick, ev);
                if !round_changed {
                    if let Some(rec) = &mut self.recorder { rec.record_display(ev); }
                }
            }
        }
        if !round_changed && self.brawl_mode && battle.finish_legacy_brawl_tick(&mut self.next_brawl_crate_tick) {
            if let Some(rec)=self.recorder.as_mut(){rec.record_post_brawl_crate();}
        }
        let events = battle.last_events().to_vec();

        // 5. Advance client interpolator & verify server checksum.
        let actual_checksum = battle.state_checksum();
        if let Some(interp) = self.interpolator.as_mut() {
            interp.advance(battle);
        } else {
            self.interpolator = Some(Interpolator::new(battle));
        }
        self.interp_elapsed_ms = 0.0;
        self.sync_seat_palette();
        let Some(battle) = self.battle.as_ref() else {
            return Ok(None);
        };

        let curr_snapshot = self
            .interpolator
            .as_ref()
            .map_or_else(|| battle.snapshot(), |i| i.current().clone());

        let mut need_snapshot_from: Option<u64> = None;
        if let Some(srv_cs) = frame.server_checksum {
            if actual_checksum != srv_cs {
                self.desync_detected = true;
                if self.last_snapshot_req_tick.is_none_or(|last| {
                    new_tick >= last.saturating_add(SNAPSHOT_REQ_COOLDOWN_TICKS)
                }) {
                    self.last_snapshot_req_tick = Some(new_tick);
                    need_snapshot_from = Some(new_tick);
                }
            } else {
                self.desync_detected = false;
            }
        }

        if round_changed || self.recorder.as_ref().is_some_and(RoundRecorder::needs_segment) {
            self.flush_active_recorder(1);
            if round_changed {
                self.next_brawl_crate_tick = None;
                self.last_say_sent_tick = None;
            }
            if let Some(b) = &self.battle {
                self.recorder = Some(RoundRecorder::start(
                    b,
                    self.match_seed,
                    self.match_fixed_maze,
                    self.seat_names.clone(),
                ));
                if let Some(rec) = &mut self.recorder { rec.record_display_anchor(&self.display, new_tick); }
            }
        }

        if let Some(from_tick) = need_snapshot_from {
            self.enqueue_msg(&ClientMsg::RequestSnapshot { from_tick });
        }

        Ok(Some(OnlineStepOutput {
            prev_snapshot,
            curr_snapshot,
            events,
            inputs,
            team_msgs,
        }))
    }

    fn handle_state_snapshot(
        &mut self,
        tick: u64,
        state_bytes: &[u8],
        snap_brawl_due: Option<u64>,
        display: &[tank_core::DisplayEvent],
    ) -> Result<(), String> {
        if self.battle.as_ref().is_some_and(|b|tick < b.tick()) {return Ok(());}
        let corrected_battle = Battle::from_state_bytes(state_bytes)
            .map_err(|e| format!("权威状态快照解码失败: {e}"))?;
        if tick!=corrected_battle.tick(){return Err("权威快照拍号不一致".into());}
        // Re-encode both sides: a legacy packet may encode identical semantics differently.
        // A matching presentation checksum cannot detect advanced spawn RNG/deadlines.
        let previous = self.battle.as_ref().map(|local| (
            local.round_number(),
            local.to_state_bytes() == corrected_battle.to_state_bytes(),
        ));

        self.state = NetConnState::InMatch;
        self.desync_detected = false;
        self.last_snapshot_req_tick = None;

        if previous.is_some_and(|(round, _)| round != corrected_battle.round_number()) {
            self.display.clear_round();
            self.recent_team_msgs.clear();
            self.pending_say = None;
            self.next_brawl_crate_tick = None;
            self.last_say_sent_tick = None;
        }

        if self.brawl_mode {
            if let Some(due) = snap_brawl_due {
                self.next_brawl_crate_tick = Some(due);
            } else if !corrected_battle.first_crate_wave_done() {
                self.next_brawl_crate_tick = None;
            } else if self.next_brawl_crate_tick.is_none()
                && corrected_battle.phase() == RoundPhase::Playing
            {
                self.next_brawl_crate_tick = Some(
                    corrected_battle
                        .tick()
                        .saturating_add(BRAWL_CRATE_INTERVAL_TICKS),
                );
            }
        } else {
            self.next_brawl_crate_tick = None;
        }

        let new_segment = self.recorder.is_none() || !matches!(previous,Some((_,true)));
        let names = self.recorder_names_for_battle(&corrected_battle);
        match previous {
            None => {
                self.interpolator = Some(Interpolator::new(&corrected_battle));
                self.interp_elapsed_ms = 0.0;
                if self.recorder.is_none() {
                    self.recorder = Some(RoundRecorder::start(
                        &corrected_battle,
                        self.match_seed,
                        self.match_fixed_maze,
                        names,
                    ));
                }
                self.battle = Some(corrected_battle);
            }
            Some((_, true)) => {
                // Local simulation matched authoritative server state 100% — preserve continuous `.ttrep` recorder!
                if let Some(interp) = self.interpolator.as_mut() {
                    interp.refresh_sandbox(&corrected_battle);
                } else {
                    self.interpolator = Some(Interpolator::new(&corrected_battle));
                }
                if self.recorder.is_none() {
                    self.recorder = Some(RoundRecorder::start(
                        &corrected_battle,
                        self.match_seed,
                        self.match_fixed_maze,
                        names,
                    ));
                }
                self.battle = Some(corrected_battle);
            }
            Some(_) => {
                // Actual state resync or tick jump: seal pre-sync segment (`>= 25` ticks) and re-anchor recorder!
                self.flush_active_recorder_with_tag(25, Some("online_pre_sync"));
                self.interpolator = Some(Interpolator::new(&corrected_battle));
                self.interp_elapsed_ms = 0.0;
                self.recorder = Some(RoundRecorder::start(
                    &corrected_battle,
                    self.match_seed,
                    self.match_fixed_maze,
                    names,
                ));
                self.battle = Some(corrected_battle);
            }
        }
        // A personalized snapshot includes only this identity's authorized data. Replace
        // the projection, so missing entries also revoke stale text after a missed frame.
        let old = self.display.snapshot(tick);
        self.display = Default::default();
        self.last_inputs.clear();
        for event in display { self.display.apply(tick, event); }
        if let Some(rec) = &mut self.recorder {
            if new_segment { rec.record_display_anchor(&self.display, tick); }
            else {
                for ev in display.iter().filter(|e| !old.contains(e)) { rec.record_display(ev); }
                for ev in old {
                    if let tank_core::DisplayEvent::Thought { slot, .. } = ev {
                        if self.display.thought(usize::from(slot),tick).is_none() {
                            rec.record_display(&tank_core::DisplayEvent::Thought{slot,text:String::new(),remaining:0});
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn recorder_names_for_battle(&self, battle: &Battle) -> Vec<String> {
        let count = battle.tanks().len();
        if self.seat_names.len() == count {
            return self.seat_names.clone();
        }
        let mut out: Vec<String> = self
            .seats
            .iter()
            .filter(|s| s.occupied && s.role != SeatRole::Spectator)
            .take(count)
            .map(|s| s.name.clone())
            .collect();
        while out.len() < count {
            let idx = out.len() + 1;
            out.push(format!("玩家 {idx}"));
        }
        out
    }

    fn flush_active_recorder(&mut self, min_ticks: u32) {
        self.flush_active_recorder_with_tag(min_ticks, None);
    }

    fn flush_active_recorder_with_tag(&mut self, min_ticks: u32, custom_tag: Option<&str>) {
        let Some(rec) = self.recorder.take() else {
            return;
        };
        let Some(replay) = rec.build_replay(min_ticks) else {
            return;
        };
        let mut replay = replay;
        replay.portraits = crate::portraits::replay_portrait_files(&self.room_portraits, usize::from(replay.tank_count));
        let Ok(bytes) = replay.encode() else {
            return;
        };
        let tag = match custom_tag {
            Some(t) => t.to_string(),
            None => {
                let room_tag = if self.room_id.is_empty() {
                    "room"
                } else {
                    self.room_id.as_str()
                };
                format!("online_{room_tag}")
            }
        };
        self.completed_replays.push(CompletedOnlineReplay {
            replay,
            bytes,
            tag,
        });
        if self.completed_replays.len() > MAX_COMPLETED_ONLINE_REPLAYS {
            let excess = self.completed_replays.len() - MAX_COMPLETED_ONLINE_REPLAYS;
            self.completed_replays.drain(0..excess);
        }
    }
}


/// Counts distinct camps across occupied seats (`Some(t)` shares team `t`, each `None` is a distinct solo camp).
fn count_distinct_camps(teams: &[Option<u8>]) -> usize {
    let mut team_mask: u16 = 0;
    let mut solo_camps = 0usize;
    for &entry in teams {
        if let Some(tid) = entry {
            if tid < 16 {
                team_mask |= 1u16 << tid;
            } else {
                solo_camps += 1;
            }
        } else {
            solo_camps += 1;
        }
    }
    (team_mask.count_ones() as usize) + solo_camps
}

/// Exact mirror of `tank_server/src/room.rs:1437-1472` custom team resolution.
fn resolve_room_custom_teams(occupied_seats: &[&LobbySeat]) -> Option<Vec<u8>> {
    let tank_count = occupied_seats.len();
    if tank_count < 2 || !occupied_seats.iter().any(|s| s.team.is_some()) {
        return None;
    }
    let mut used = [false; 256];
    for seat in occupied_seats {
        if let Some(t) = seat.team {
            used[usize::from(t)] = true;
        }
    }
    let mut next_solo = 0u8;
    let mut teams_vec = Vec::with_capacity(tank_count);
    for seat in occupied_seats {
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
    if distinct.len() < 2 || distinct.len() == tank_count {
        None
    } else {
        Some(teams_vec)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tank_core::ReplayActionKind;
    use tank_net::{decode_client_msg_ext};

    fn make_seat(
        slot: u8,
        occupied: bool,
        role: SeatRole,
        name: &str,
        team: Option<u8>,
    ) -> LobbySeat {
        LobbySeat {
            slot,
            occupied,
            connected: occupied,
            role,
            ready: true,
            name: name.to_string(),
            team,
        }
    }

    /// A formal spectator of a 2v2 room (slots 0-1 team 0, 2-3 team 1) that has seen
    /// one message from each team.
    pub(crate) fn spectator_of_2v2_with_chat() -> NetClient {
        let cfg = RoomConfig { max_tanks: 4, team_2v2: true, ..RoomConfig::default() };
        let mut client = NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws", "watch", "看客", SeatRole::Spectator, None);
        let seats = vec![
            make_seat(0, true, SeatRole::BotBridge, "Red1", Some(0)),
            make_seat(1, true, SeatRole::ServerLaika, "Red2", Some(0)),
            make_seat(2, true, SeatRole::BotBridge, "Blue1", Some(1)),
            make_seat(3, true, SeatRole::ServerLaika, "Blue2", Some(1)),
        ];
        let welcome = ServerMsg::Welcome {
            client_id: 9,
            reconnect_token: 9,
            your_slot: None,
            is_host: false,
            room_id: "watch".into(),
            config: cfg.clone(),
            seats,
        };
        client.on_ws_binary(&welcome.encode(), 0.0).unwrap();
        let start = ServerMsg::MatchStart(MatchStartInfo {
            seed: 4399,
            tank_count: 4,
            fixed_maze: Some(MazeOptions { width: 10, height: 7, open_dead_ends: false }),
            options: cfg.to_battle_options(),
            seat_names: vec!["Red1".into(), "Red2".into(), "Blue1".into(), "Blue2".into()],
            your_slot: None,
            mode: tank_core::MatchMode::Classic,
            brawl_mode: false,
            spread_spawns: true,
            team_2v2: true,
        });
        client.on_ws_binary(&start.encode(), 5.0).unwrap();
        assert_eq!(client.state(), NetConnState::InMatch);
        let msgs = vec![
            NetTeamMsg { from: 0, tick: 0, text: "红队进攻".into() },
            NetTeamMsg { from: 2, tick: 0, text: "蓝队防守".into() },
        ];
        let frame = TickFrame { tick: 1, inputs: vec![0, 0, 0, 0], server_checksum: None };
        let wire = tank_net::encode_tick_broadcast_with_receipt(&frame, &[], &msgs, None);
        client.on_ws_binary(&wire, 40.0).unwrap();
        assert_eq!(client.recent_team_msgs().len(), 2);
        let _ = client.drain_outbound();
        client
    }

    #[test]
    fn only_a_real_laika_gets_the_laika_look() {
        for (name, yes) in [
            ("Laika", true), ("laika", true), ("Laika-2", true), ("Laika 1", true), ("Laika2", true),
            ("Laika AI", true), (" Laika_3 ", true),
            ("LaikaFan", false), ("Laika+", false), ("Laika-Killer", false), ("Laikabot", false), ("", false),
        ] {
            assert_eq!(crate::assets::is_builtin_laika_name(name), yes, "{name:?}");
        }
        let mut client = NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws", "r", "P1", SeatRole::Human, None);
        let lobby = |seat1: LobbySeat| ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: RoomConfig::default(),
            seats: vec![make_seat(0, true, SeatRole::Human, "P1", None), seat1],
        };
        // An SDK bot whose name merely starts with "Laika" is not Laika.
        client.on_ws_binary(&lobby(make_seat(1, true, SeatRole::BotBridge, "LaikaFan", None)).encode(), 0.0).unwrap();
        assert!(!client.is_laika_1v1());
        client.on_ws_binary(&lobby(make_seat(1, true, SeatRole::BotBridge, "Laika-1", None)).encode(), 1.0).unwrap();
        assert!(!client.is_laika_1v1(), "the seat's role decides, not its name");
        client.on_ws_binary(&lobby(make_seat(1, true, SeatRole::ServerLaika, "随便叫", None)).encode(), 2.0).unwrap();
        assert!(client.is_laika_1v1());
    }

    fn decode_sent_client_msgs(outbound: &[NetOutbound]) -> Vec<ClientMsg> {
        outbound
            .iter()
            .filter_map(|item| match item {
                NetOutbound::SendBinary(bytes) => {
                    decode_client_msg_ext(bytes).ok().map(|(msg, _, _)| msg)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn my_portrait_goes_out_on_welcome_and_room_pictures_come_back_as_events() {
        let mut client = NetClient::new();
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 5];
        client.set_own_portrait(jpeg.clone());
        assert!(client.drain_outbound().is_empty(), "not sent before joining");
        client.connect("ws://127.0.0.1:18080/ws", "pic", "P", SeatRole::Human, None);
        client.on_ws_open();
        let _ = client.drain_outbound();
        let welcome = ServerMsg::Welcome {
            client_id: 1, reconnect_token: 3, your_slot: Some(0), is_host: true,
            room_id: "pic".into(), config: RoomConfig::default(), seats: vec![],
        };
        client.on_ws_binary(&welcome.encode(), 0.0).unwrap();
        assert_eq!(decode_sent_client_msgs(&client.drain_outbound()), vec![ClientMsg::SetPortrait { bytes: jpeg.clone() }]);
        client.on_ws_binary(&ServerMsg::Portrait { slot: 3, bytes: jpeg.clone() }.encode(), 1.0).unwrap();
        let events = client.drain_portrait_events();
        assert_eq!(events.last(), Some(&PortraitEvent::Set { slot: 3, bytes: jpeg.clone() }));
        assert_eq!(crate::portraits::replay_portrait_files(&client.room_portraits, 4), [(3, jpeg.clone())]);
        client.set_own_portrait(vec![]);
        assert_eq!(decode_sent_client_msgs(&client.drain_outbound()), vec![ClientMsg::SetPortrait { bytes: vec![] }]);
        // As host, a server bot's seat takes a picture too.
        client.set_seat_portrait(2, jpeg.clone());
        assert_eq!(decode_sent_client_msgs(&client.drain_outbound()), vec![ClientMsg::SetSeatPortrait { slot: 2, bytes: jpeg.clone() }]);
        client.disconnect();
        assert_eq!(client.drain_portrait_events(), vec![PortraitEvent::Reset]);
        assert!(client.room_portraits.is_empty());
    }

    #[test]
    fn early_spectator_welcome_preserves_only_same_player_credentials() {
        for role in [SeatRole::Human, SeatRole::BotBridge] {
            let mut client = NetClient::new();
            let url = "ws://127.0.0.1:18080/ws";
            let welcome = |token,slot| ServerMsg::Welcome {
                client_id: 1, reconnect_token: token, your_slot: slot, is_host: false,
                room_id:"retry".into(), config:RoomConfig::default(), seats:vec![],
            }.encode();
            for (slot,token) in [(Some(0),7),(None,9),(Some(0),7)] {
                client.connect(url,"retry","P",role,None);
                client.on_ws_open();
                let messages=decode_sent_client_msgs(&client.drain_outbound());
                if token == 9 || client.reconnect_token().is_some() {
                    assert!(matches!(messages.last(),Some(ClientMsg::JoinRoom{reconnect_token:Some(7),..})));
                }
                client.on_ws_binary(&welcome(token,slot),0.).unwrap();
                assert_eq!(client.reconnect_token(),Some(7));
                assert_eq!(client.your_slot,slot);
            }
            client.connect(url,"retry","P",SeatRole::Spectator,None);
            assert_eq!(client.reconnect_token(),None);
            client.on_ws_binary(&welcome(10,None),0.).unwrap();
            assert_eq!(client.reconnect_token(),Some(10));
            client.connect(url,"other","P",role,None);
            assert_eq!(client.reconnect_token(),None);
        }
    }

    #[test]
    fn t05_auto_room_plan_strictly_waits_for_seat_and_team_echoes_before_start_match() {
        let cfg = RoomConfig {
            max_tanks: 4,
            brawl_mode: false,
            large_maze: true,
            team_2v2: false,
            ..RoomConfig::default()
        };
        let plan = AutoRoomPlan {
            config: cfg,
            bot_kinds: vec![1, 2, 0],
            target_teams: Some(vec![Some(0), Some(0), Some(1), Some(1)]),
        };

        let mut client = NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws", "t05-room", "HostP1", SeatRole::Human, Some(plan));
        let out0 = client.drain_outbound();
        assert_eq!(
            out0,
            vec![NetOutbound::Connect {
                ws_url: "ws://127.0.0.1:18080/ws".to_string()
            }]
        );

        client.on_ws_open();
        let join_msgs = decode_sent_client_msgs(&client.drain_outbound());
        assert_eq!(join_msgs.len(), 1);
        assert!(matches!(join_msgs[0], ClientMsg::JoinRoom { .. }));

        // 1. Server sends Welcome with only Host seated (slot 0).
        let welcome = ServerMsg::Welcome {
            client_id: 1,
            reconnect_token: 0xABCD,
            your_slot: Some(0),
            is_host: true,
            room_id: "t05-room".to_string(),
            config: RoomConfig::default(),
            seats: vec![
                make_seat(0, true, SeatRole::Human, "HostP1", None),
                make_seat(1, false, SeatRole::Human, "", None),
                make_seat(2, false, SeatRole::Human, "", None),
                make_seat(3, false, SeatRole::Human, "", None),
            ],
        };
        client.on_ws_binary(&welcome.encode(), 100.0).unwrap();

        // Must ONLY emit the portrait hello, SetConfig + 3 AddBot commands — ZERO SetTeams and ZERO StartMatch!
        let step1_msgs = decode_sent_client_msgs(&client.drain_outbound());
        assert_eq!(
            step1_msgs,
            vec![
                ClientMsg::SetPortrait { bytes: vec![] },
                ClientMsg::HostCommand(HostAction::SetConfig(cfg)),
                ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 1 }),
                ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 2 }),
                ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 0 }),
            ]
        );

        // 2. Transitional LobbyUpdate with only 2 occupied seats -> must NOT send SetTeams or StartMatch yet!
        let partial_lobby = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: cfg,
            seats: vec![
                make_seat(0, true, SeatRole::Human, "HostP1", None),
                make_seat(1, true, SeatRole::BotBridge, "Master4399", None),
                make_seat(2, false, SeatRole::Human, "", None),
                make_seat(3, false, SeatRole::Human, "", None),
            ],
        };
        client.on_ws_binary(&partial_lobby.encode(), 120.0).unwrap();
        assert!(client.drain_outbound().is_empty());

        // 3. LobbyUpdate with all 4 seats occupied (teams still None) -> sends ONLY SetTeams, still NO StartMatch!
        let all_seated_lobby = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: cfg,
            seats: vec![
                make_seat(0, true, SeatRole::Human, "HostP1", None),
                make_seat(1, true, SeatRole::BotBridge, "Master4399", None),
                make_seat(2, true, SeatRole::BotBridge, "Sniper", None),
                make_seat(3, true, SeatRole::ServerLaika, "Laika", None),
            ],
        };
        client
            .on_ws_binary(&all_seated_lobby.encode(), 140.0)
            .unwrap();
        let step3_msgs = decode_sent_client_msgs(&client.drain_outbound());
        assert_eq!(
            step3_msgs,
            vec![ClientMsg::HostCommand(HostAction::SetTeams {
                len: 4,
                teams: [0, 0, 1, 1, 0, 0, 0, 0],
            })]
        );

        // 4. Final LobbyUpdate echoing matching `seat.team` on all 4 seats -> NOW sends StartMatchChecked!
        let teams_echoed_lobby = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: cfg,
            seats: vec![
                make_seat(0, true, SeatRole::Human, "HostP1", Some(0)),
                make_seat(1, true, SeatRole::BotBridge, "Master4399", Some(0)),
                make_seat(2, true, SeatRole::BotBridge, "Sniper", Some(1)),
                make_seat(3, true, SeatRole::ServerLaika, "Laika", Some(1)),
            ],
        };
        client
            .on_ws_binary(&teams_echoed_lobby.encode(), 160.0)
            .unwrap();
        let step4_msgs = decode_sent_client_msgs(&client.drain_outbound());
        let mut expected_seats = [ExpectedSeatSpec::default(); MAX_PLAYERS];
        expected_seats[0] = ExpectedSeatSpec {
            slot: 0,
            role: SeatRole::Human,
            team: Some(0),
        };
        expected_seats[1] = ExpectedSeatSpec {
            slot: 1,
            role: SeatRole::BotBridge,
            team: Some(0),
        };
        expected_seats[2] = ExpectedSeatSpec {
            slot: 2,
            role: SeatRole::BotBridge,
            team: Some(1),
        };
        expected_seats[3] = ExpectedSeatSpec {
            slot: 3,
            role: SeatRole::ServerLaika,
            team: Some(1),
        };
        assert_eq!(
            step4_msgs,
            vec![ClientMsg::HostCommand(HostAction::StartMatchChecked {
                seed: None,
                expected_len: 4,
                expected_seats,
            })]
        );
        assert!(client.last_error().is_none());
    }

    #[test]
    fn t05_team_count_mismatch_blocks_start_match_and_never_degrades_to_ffa() {
        // Case A: AutoRoomPlan where target_teams has 3 entries for 2 occupied seats.
        let bad_plan = AutoRoomPlan {
            config: RoomConfig::default(),
            bot_kinds: vec![1],
            target_teams: Some(vec![Some(0), Some(0), Some(1)]),
        };
        let mut client = NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws", "mismatch-room", "Host", SeatRole::Human, Some(bad_plan));
        let _ = client.drain_outbound();

        let welcome = ServerMsg::Welcome {
            client_id: 1,
            reconnect_token: 99,
            your_slot: Some(0),
            is_host: true,
            room_id: "mismatch-room".to_string(),
            config: RoomConfig::default(),
            seats: vec![make_seat(0, true, SeatRole::Human, "Host", None)],
        };
        client.on_ws_binary(&welcome.encode(), 10.0).unwrap();
        let _ = client.drain_outbound();

        let two_seated = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: RoomConfig::default(),
            seats: vec![
                make_seat(0, true, SeatRole::Human, "Host", None),
                make_seat(1, true, SeatRole::BotBridge, "Master4399", None),
            ],
        };
        client.on_ws_binary(&two_seated.encode(), 20.0).unwrap();

        let sent = decode_sent_client_msgs(&client.drain_outbound());
        assert!(
            !sent.iter().any(|m| matches!(
                m,
                ClientMsg::HostCommand(
                    HostAction::StartMatch { .. } | HostAction::StartMatchChecked { .. }
                )
            )),
            "must send 0 StartMatch/StartMatchChecked when target_teams count mismatches occupied seats"
        );
        assert!(
            client
                .last_error()
                .is_some_and(|e| e.contains("不一致") || e.contains("阻止开局")),
            "expected clear Chinese mismatch error, got {:?}",
            client.last_error()
        );

        // Case B: Manual `host_request_start_match(Some(&[Some(0), Some(1)]))` when server echo still has `[None, None]`.
        let err = client
            .host_request_start_match(Some(&[Some(0), Some(1)]))
            .expect_err("must reject un-echoed team assignment");
        assert!(err.contains("尚未与服务器确认同步"));
        assert!(client.drain_outbound().is_empty());
    }

    #[test]
    fn t3_bot_bridge_never_triggers_laika_1v1_dark_gray_skin() {
        let mut client = NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws", "duel-room", "P1", SeatRole::Human, None);
        let _ = client.drain_outbound();

        // 1v1 against external/subprocess `SeatRole::BotBridge` ("Master4399" / "MySdkBot") -> false!
        let welcome_bridge = ServerMsg::Welcome {
            client_id: 1,
            reconnect_token: 1,
            your_slot: Some(0),
            is_host: true,
            room_id: "duel-room".to_string(),
            config: RoomConfig::default(),
            seats: vec![
                make_seat(0, true, SeatRole::Human, "P1", None),
                make_seat(1, true, SeatRole::BotBridge, "Master4399", None),
            ],
        };
        client.on_ws_binary(&welcome_bridge.encode(), 0.0).unwrap();
        assert!(!client.is_laika_1v1());

        let lobby_sdk = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: RoomConfig::default(),
            seats: vec![
                make_seat(0, true, SeatRole::Human, "P1", None),
                make_seat(1, true, SeatRole::BotBridge, "MySdkBot", None),
            ],
        };
        client.on_ws_binary(&lobby_sdk.encode(), 10.0).unwrap();
        assert!(!client.is_laika_1v1());

        // 1v1 against `SeatRole::ServerLaika` -> true!
        let lobby_laika = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: RoomConfig::default(),
            seats: vec![
                make_seat(0, true, SeatRole::Human, "P1", None),
                make_seat(1, true, SeatRole::ServerLaika, "Laika-1", None),
            ],
        };
        client.on_ws_binary(&lobby_laika.encode(), 20.0).unwrap();
        assert!(client.is_laika_1v1());
        assert_eq!(client.human_slot_mask(), 1u16);
    }

    #[test]
    fn t4_team_say_sanitizes_enforces_5_tick_cooldown_and_records_ttrep_v2() {
        let cfg = RoomConfig {
            max_tanks: 4,
            team_2v2: true,
            ..RoomConfig::default()
        };
        let mut client = NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws", "t4-room", "Red1", SeatRole::BotBridge, None);
        let _ = client.drain_outbound();

        let welcome = ServerMsg::Welcome {
            client_id: 1,
            reconnect_token: 7,
            your_slot: Some(0),
            is_host: true,
            room_id: "t4-room".to_string(),
            config: cfg,
            seats: vec![
                make_seat(0, true, SeatRole::BotBridge, "Red1", Some(0)),
                make_seat(1, true, SeatRole::Human, "Red2", Some(0)),
                make_seat(2, true, SeatRole::ServerLaika, "Blue1", Some(1)),
                make_seat(3, true, SeatRole::ServerLaika, "Blue2", Some(1)),
            ],
        };
        client.on_ws_binary(&welcome.encode(), 0.0).unwrap();
        // Welcome also announces portrait support (empty: no picture of my own).
        assert_eq!(decode_sent_client_msgs(&client.drain_outbound()), vec![ClientMsg::SetPortrait { bytes: vec![] }]);

        let start = ServerMsg::MatchStart(MatchStartInfo {
            seed: 4399,
            tank_count: 4,
            fixed_maze: Some(MazeOptions {
                width: 10,
                height: 7,
                open_dead_ends: false,
            }),
            options: cfg.to_battle_options(),
            seat_names: vec![
                "Red1".into(),
                "Red2".into(),
                "Blue1".into(),
                "Blue2".into(),
            ],
            your_slot: Some(0),
            mode: tank_core::MatchMode::Classic, brawl_mode: false,
            spread_spawns: true,
            team_2v2: true,
        });
        client.on_ws_binary(&start.encode(), 5.0).unwrap();
        assert_eq!(client.state(), NetConnState::InMatch);

        // Control-only string rejected; dirty string sanitized and sent at tick 0.
        assert!(!client.queue_team_say("\x00\x07   "));
        assert!(client.queue_team_say("  侧翼\x07包抄\n快上  "));
        client.send_local_input(TankInput::default(), None);
        let sent0 = client.drain_outbound();
        assert_eq!(sent0.len(), 1);
        let NetOutbound::SendBinary(ref wire0) = sent0[0] else {
            panic!("expected SendBinary");
        };
        let (_, _, say0) = decode_client_msg_ext(wire0).unwrap();
        assert_eq!(say0.as_deref(), Some("侧翼 包抄 快上"));

        // An outbound message has no authority to alter our local recording.
        assert!(client.recorder.as_ref().unwrap().build_replay(0).unwrap().team_messages().is_empty());
        // Step ticks 1..=5 with an incoming teammate message on tick 1; verify local cooldown blocks re-say on ticks 0..=4.
        for tick in 1..=5u64 {
            assert!(
                battle_tick(&client) < TEAM_SAY_COOLDOWN_TICKS,
                "expected pre-step tick < 5"
            );
            assert!(
                !client.queue_team_say("冷却中发言"),
                "tick {} (< 5) must reject team say under 5-tick cooldown",
                battle_tick(&client)
            );
            let incoming_msgs = if tick == 1 {
                vec![NetTeamMsg {
                    from: 1,
                    tick: 0,
                    text: "收到，中路掩护".to_string(),
                }]
            } else {
                Vec::new()
            };
            let own=NetTeamMsg{from:0,tick,text:"侧翼 包抄 快上".into()};
            let broadcast = tank_net::encode_tick_broadcast_with_receipt(
                &TickFrame {
                    tick,
                    inputs: vec![0, 0, 0, 0],
                    server_checksum: None,
                },
                &[],
                &incoming_msgs, (tick==1).then_some(&own),
            );
            let steps = client.on_ws_binary(&broadcast, tick as f64 * 40.0).unwrap();
            assert_eq!(steps.len(), 1);
            if tick == 1 {
                assert_eq!(steps[0].team_msgs.len(), 1);
                assert_eq!(steps[0].team_msgs[0].text, "收到，中路掩护");
            }
        }

        assert_eq!(client.recent_team_msgs().len(), 1);
        assert_eq!(client.recent_team_msgs()[0].text, "收到，中路掩护");

        // Now `battle.tick() == 5 >= 0 + 5` -> cooldown expired, next team say succeeds!
        assert!(client.queue_team_say("准备集火"));
        client.send_local_input(TankInput::default(), None);
        let sent5 = client.drain_outbound();
        let NetOutbound::SendBinary(ref wire5) = sent5[0] else {
            panic!("expected SendBinary");
        };
        let (_, _, say5) = decode_client_msg_ext(wire5).unwrap();
        assert_eq!(say5.as_deref(), Some("准备集火"));

        // Disconnect flushes recorded `.ttrep` v2 containing `ReplayActionKind::TeamSay`.
        client.disconnect();
        let replays = client.drain_completed_replays();
        assert_eq!(replays.len(), 1);
        let decoded = TtrepReplay::decode(&replays[0].bytes).expect("valid .ttrep v2");
        assert!(decoded.team_messages().contains(&(0,0,"侧翼 包抄 快上")));
        assert!(!decoded.team_messages().iter().any(|(_,_,s)|*s=="准备集火"));
        assert!(decoded.tick_actions.iter().any(|act| {
            act.tick == 0
                && act.kind
                    == ReplayActionKind::TeamSay {
                        slot: 1,
                        text: "收到，中路掩护".to_string(),
                    }
        }));
    }

    #[test]
    fn repeated_forward_gap_retries_without_advancing_client() {
        let mut client=NetClient::new();
        let info=MatchStartInfo{seed:7,tank_count:2,fixed_maze:None,
            options:RoomConfig::default().to_battle_options(),seat_names:vec![],your_slot:Some(0),
            mode: tank_core::MatchMode::Classic, brawl_mode:false,spread_spawns:false,team_2v2:false};
        client.on_ws_binary(&ServerMsg::MatchStart(info).encode(),0.).unwrap();
        let _=client.drain_outbound();
        for (tick,want) in [(7,true),(8,false),(36,false),(37,true)] {
            client.on_ws_binary(&ServerMsg::TickBroadcast(TickFrame{tick,inputs:vec![0,0],server_checksum:None}).encode(),0.).unwrap();
            assert_eq!(client.drain_outbound().len(),usize::from(want));
            assert_eq!(battle_tick(&client),0);
        }
    }

    fn battle_tick(client: &NetClient) -> u64 {
        client.battle().map_or(0, Battle::tick)
    }

    #[test]
    fn checksum_mismatch_requests_snapshot_and_state_snapshot_heals_desync() {
        let cfg = RoomConfig::default();
        let mut client = NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws", "sync-room", "P1", SeatRole::Human, None);
        let _ = client.drain_outbound();

        let start_info = MatchStartInfo {
            seed: 2026,
            tank_count: 2,
            fixed_maze: None,
            options: cfg.to_battle_options(),
            seat_names: vec!["P1".into(), "Laika-1".into()],
            your_slot: Some(0),
            mode: tank_core::MatchMode::Classic, brawl_mode: false,
            spread_spawns: false,
            team_2v2: false,
        };
        client
            .on_ws_binary(&ServerMsg::MatchStart(start_info.clone()).encode(), 0.0)
            .unwrap();

        // Build an independent authoritative server battle that has different inputs so checksum diverges.
        let mut server_battle = Battle::new_configured_round(
            2,
            start_info.options,
            None,
            start_info.seed,
            false,
            false,
        )
        .unwrap();
        let fire_inp = TankInput {
            forward: true,
            fire: true,
            ..TankInput::default()
        };
        server_battle
            .step(&[fire_inp, TankInput::default()])
            .unwrap();
        let authoritative_cs = server_battle.state_checksum();

        // Send TickBroadcast with idle inputs `[0, 0]` to client, but attach `authoritative_cs` -> mismatch!
        let bad_frame = ServerMsg::TickBroadcast(TickFrame {
            tick: 1,
            inputs: vec![0, 0],
            server_checksum: Some(authoritative_cs),
        });
        client.on_ws_binary(&bad_frame.encode(), 40.0).unwrap();
        assert!(client.desync_detected());

        let req_msgs = decode_sent_client_msgs(&client.drain_outbound());
        assert_eq!(
            req_msgs,
            vec![ClientMsg::RequestSnapshot { from_tick: 1 }]
        );

        // Server responds with authoritative `StateSnapshot` -> client heals to exact checksum!
        let snap_msg = ServerMsg::StateSnapshot {
            tick: server_battle.tick(),
            state_bytes: server_battle.to_state_bytes(),
        };
        client.on_ws_binary(&snap_msg.encode(), 50.0).unwrap();
        assert!(!client.desync_detected());
        assert_eq!(
            client.battle().unwrap().state_checksum(),
            authoritative_cs
        );

        // Also verify Ping/Pong RTT measurement and 120Hz interpolation alpha progression.
        client.tick_ping(1000.0);
        client.tick_ping(1500.0); // within 2000ms -> throttled
        let ping_msgs = decode_sent_client_msgs(&client.drain_outbound());
        assert_eq!(
            ping_msgs,
            vec![ClientMsg::Ping {
                client_time_ms: 1000
            }]
        );
        let pong = ServerMsg::Pong {
            client_time_ms: 1000,
            server_tick: 1,
        };
        client.on_ws_binary(&pong.encode(), 1024.0).unwrap();
        assert_eq!(client.rtt_ms(), Some(24));
        let alpha = client.advance_interpolation_ms(20.0);
        assert!((alpha - 0.5).abs() < 1e-4);
        assert!(client.render_frame(alpha).is_some());
    }

    fn replay_ttrep_checksum(raw_ttrep: &[u8]) -> (u32, u64) {
        let rep = TtrepReplay::decode(raw_ttrep).expect("decode .ttrep");
        let mut battle = rep.build_battle().expect("build replay battle");
        let mut inputs_buf = Vec::new();
        let mut hits_buf = Vec::new();
        for tick_idx in 0..rep.total_ticks {
            assert!(
                rep.step_replay_tick(&mut battle, tick_idx, &mut inputs_buf, &mut hits_buf),
                "step_replay_tick({tick_idx}) failed"
            );
        }
        (rep.total_ticks, battle.state_checksum())
    }

    #[test]
    fn seed_78_hidden_rng_snapshot_seals_once_and_reanchors_to_full_state() {
        let options = RoomConfig::default().to_battle_options();
        let info = MatchStartInfo { seed: 78, options, tank_count: 2, fixed_maze: None,
            seat_names: vec!["A".into(), "B".into()], your_slot: Some(0), mode: tank_core::MatchMode::Classic, brawl_mode: false,
            spread_spawns: false, team_2v2: false };
        let mut authority = Battle::new_configured_round(2, options, None, 78, false, false).unwrap();
        let mut client = NetClient::new();
        client.on_ws_binary(&ServerMsg::MatchStart(info).encode(), 0.0).unwrap();
        for tick in 1..=1000 {
            authority.step(&[TankInput::default(); 2]).unwrap();
            let packet = ServerMsg::TickBroadcast(TickFrame { tick, inputs: vec![0; 2],
                server_checksum: Some(authority.state_checksum()) });
            client.on_ws_binary(&packet.encode(), 40.0 * tick as f64).unwrap();
            if tick == 26 {
                let before = authority.to_state_bytes();
                let visible = authority.state_checksum();
                assert!(!authority.debug_spawn_crate());
                assert_eq!(visible, authority.state_checksum());
                assert_ne!(before, authority.to_state_bytes());
            }
            if tick == 26 || tick % 100 == 0 {
                let state = authority.to_state_bytes();
                client.on_ws_binary(&ServerMsg::StateSnapshot { tick, state_bytes: state.clone() }.encode(), 40.0 * tick as f64).unwrap();
                assert_eq!(client.battle().unwrap().to_state_bytes(), state);
                let sealed = client.drain_completed_replays();
                if tick == 26 {
                    assert_eq!(sealed.len(), 1);
                    assert_eq!(sealed[0].replay.total_ticks, 26);
                } else { assert!(sealed.is_empty(), "identical periodic snapshot cut recorder at {tick}"); }
            }
        }
        let (_, bytes) = client.flush_partial_replay_for_unload().unwrap();
        let replay = tank_core::TtrepReplay::decode(&bytes).unwrap();
        assert_eq!(replay.total_ticks, 974);
        let mut rb = replay.build_battle().unwrap();
        let (mut inputs, mut hits) = (vec![], vec![]);
        for i in 0..replay.total_ticks { assert!(replay.step_replay_tick(&mut rb,i,&mut inputs,&mut hits)); }
        assert_eq!(rb.to_state_bytes(), authority.to_state_bytes());
        assert_eq!(client.battle().unwrap().to_state_bytes(), authority.to_state_bytes());
    }

    #[test]
    fn state_snapshot_resync_reanchors_ttrep_to_authoritative_checksum_while_zero_desync_stays_unbroken() {
        let cfg = RoomConfig::default();
        let start_info = MatchStartInfo {
            seed: 0x4399_2026,
            tank_count: 2,
            fixed_maze: Some(MazeOptions {
                width: 8,
                height: 5,
                open_dead_ends: true,
            }),
            options: cfg.to_battle_options(),
            seat_names: vec!["P1".into(), "Laika".into()],
            your_slot: Some(0),
            mode: tank_core::MatchMode::Classic, brawl_mode: false,
            spread_spawns: true,
            team_2v2: false,
        };

        // --- Part 1: Forced desync at tick 26 -> seals `online_pre_sync`, re-anchors post-sync `.ttrep` ---
        let mut server_battle = Battle::new_configured_round(
            2,
            start_info.options,
            start_info.fixed_maze,
            start_info.seed,
            start_info.spread_spawns,
            start_info.team_2v2,
        )
        .unwrap();
        let mut client = NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws", "resync-ttrep", "P1", SeatRole::Human, None);
        let _ = client.drain_outbound();
        client
            .on_ws_binary(&ServerMsg::MatchStart(start_info.clone()).encode(), 0.0)
            .unwrap();

        let drive_p0 = TankInput {
            forward: true,
            left: true,
            ..TankInput::default()
        };
        let drive_byte = encode_input_byte(drive_p0);

        // Ticks 1..=25: identical inputs on server and client.
        for tick in 1..=25u64 {
            server_battle
                .step(&[drive_p0, TankInput::default()])
                .unwrap();
            let tb = ServerMsg::TickBroadcast(TickFrame {
                tick,
                inputs: vec![drive_byte, 0],
                server_checksum: None,
            });
            client.on_ws_binary(&tb.encode(), tick as f64 * 40.0).unwrap();
        }

        // Tick 26: force desync (server fires + turns right, client receives `[0, 0]`).
        let desync_inp = TankInput {
            forward: true,
            right: true,
            fire: true,
            ..TankInput::default()
        };
        server_battle
            .step(&[desync_inp, TankInput::default()])
            .unwrap();
        let bad_tb = ServerMsg::TickBroadcast(TickFrame {
            tick: 26,
            inputs: vec![0, 0],
            server_checksum: Some(server_battle.state_checksum()),
        });
        client.on_ws_binary(&bad_tb.encode(), 1040.0).unwrap();
        assert!(client.desync_detected());

        // Authoritative StateSnapshot at tick 26 heals state AND seals 26-tick `online_pre_sync`.
        let snap26 = ServerMsg::StateSnapshot {
            tick: server_battle.tick(),
            state_bytes: server_battle.to_state_bytes(),
        };
        client.on_ws_binary(&snap26.encode(), 1050.0).unwrap();
        assert!(!client.desync_detected());

        let pre_sync_replays = client.drain_completed_replays();
        assert_eq!(pre_sync_replays.len(), 1);
        assert_eq!(pre_sync_replays[0].tag, "online_pre_sync");
        assert_eq!(pre_sync_replays[0].replay.total_ticks, 26);

        // Ticks 27..=56 (30 post-resync ticks) on both server and client.
        for tick in 27..=56u64 {
            let p1_in = TankInput {
                forward: tick % 2 == 0,
                left: tick % 3 == 0,
                ..TankInput::default()
            };
            let b0 = drive_byte;
            let b1 = encode_input_byte(p1_in);
            server_battle.step(&[drive_p0, p1_in]).unwrap();
            let tb = ServerMsg::TickBroadcast(TickFrame {
                tick,
                inputs: vec![b0, b1],
                server_checksum: Some(server_battle.state_checksum()),
            });
            client.on_ws_binary(&tb.encode(), tick as f64 * 40.0).unwrap();
            assert!(!client.desync_detected());
        }

        let auth_final_cs = server_battle.state_checksum();
        assert_eq!(client.battle().unwrap().state_checksum(), auth_final_cs);

        // Flush partial replay on unload (`A4`): must return `online_partial` whose replayed checksum == authoritative!
        let (partial_tag, partial_bytes) = client
            .flush_partial_replay_for_unload()
            .expect("30 post-resync ticks >= 25 must flush partial replay");
        assert_eq!(partial_tag, "online_partial");
        assert!(
            client.flush_partial_replay_for_unload().is_none(),
            "immediate second unload call must not duplicate upload"
        );
        let (replayed_ticks, replayed_cs) = replay_ttrep_checksum(&partial_bytes);
        assert_eq!(replayed_ticks, 30);
        assert_eq!(
            replayed_cs, auth_final_cs,
            "post-resync .ttrep must replay to exact authoritative server Battle::state_checksum()"
        );

        // --- Part 2: Zero-desync `StateSnapshot` keeps a single unbroken `.ttrep` ---
        let mut clean_server = Battle::new_configured_round(
            2,
            start_info.options,
            start_info.fixed_maze,
            start_info.seed,
            start_info.spread_spawns,
            start_info.team_2v2,
        )
        .unwrap();
        let mut clean_client = NetClient::new();
        clean_client.connect("ws://127.0.0.1:18080/ws", "clean-ttrep", "P1", SeatRole::Human, None);
        let _ = clean_client.drain_outbound();
        clean_client
            .on_ws_binary(&ServerMsg::MatchStart(start_info).encode(), 0.0)
            .unwrap();

        for tick in 1..=60u64 {
            clean_server
                .step(&[drive_p0, TankInput::default()])
                .unwrap();
            let tb = ServerMsg::TickBroadcast(TickFrame {
                tick,
                inputs: vec![drive_byte, 0],
                server_checksum: Some(clean_server.state_checksum()),
            });
            clean_client
                .on_ws_binary(&tb.encode(), tick as f64 * 40.0)
                .unwrap();
            if tick == 30 {
                // Mid-round matching StateSnapshot (`prev_sig == Some(new_sig)`) must NOT split recorder!
                let same_snap = ServerMsg::StateSnapshot {
                    tick: clean_server.tick(),
                    state_bytes: clean_server.to_state_bytes(),
                };
                clean_client
                    .on_ws_binary(&same_snap.encode(), 1205.0)
                    .unwrap();
                assert!(
                    clean_client.drain_completed_replays().is_empty(),
                    "zero-desync StateSnapshot must not seal/split pre-sync replay"
                );
            }
        }

        clean_client.disconnect();
        let unbroken = clean_client.drain_completed_replays();
        assert_eq!(unbroken.len(), 1);
        assert_eq!(unbroken[0].replay.total_ticks, 60);
        let (unbroken_ticks, unbroken_cs) = replay_ttrep_checksum(&unbroken[0].bytes);
        assert_eq!(unbroken_ticks, 60);
        assert_eq!(unbroken_cs, clean_server.state_checksum());
    }

    #[test]
    fn mid_brawl_state_snapshot_ext_preserves_extra_crate_spawn_tick_alignment() {
        let cfg = RoomConfig {
            brawl_mode: true,
            crate_interval_mult: 0.05,
            ..RoomConfig::default()
        };
        let start_info = MatchStartInfo {
            seed: 0x4399_B2A1,
            tank_count: 2,
            fixed_maze: Some(MazeOptions {
                width: 8,
                height: 5,
                open_dead_ends: true,
            }),
            options: cfg.to_battle_options(),
            seat_names: vec!["P1".into(), "Laika".into()],
            your_slot: Some(0),
            mode: tank_core::MatchMode::Classic, brawl_mode: true,
            spread_spawns: true,
            team_2v2: false,
        };

        let mut server_battle = Battle::new_configured_round(
            2,
            start_info.options,
            start_info.fixed_maze,
            start_info.seed,
            start_info.spread_spawns,
            start_info.team_2v2,
        )
        .unwrap();
        let mut server_next_brawl_due: Option<u64> = None;

        let step_server_brawl = |battle: &mut Battle, due_opt: &mut Option<u64>| {
            let prev_round = battle.round_number();
            let _ = battle
                .step(&[TankInput::default(), TankInput::default()])
                .unwrap();
            let new_tick = battle.tick();
            if battle.round_number() == prev_round
                && battle.phase() == RoundPhase::Playing
                && battle.first_crate_wave_done()
            {
                match *due_opt {
                    None => *due_opt = Some(new_tick.saturating_add(BRAWL_CRATE_INTERVAL_TICKS)),
                    Some(due) if new_tick >= due => {
                        let _ = battle.debug_spawn_crate();
                        *due_opt = Some(new_tick.saturating_add(BRAWL_CRATE_INTERVAL_TICKS));
                    }
                    Some(_) => {}
                }
            }
            new_tick
        };

        // Advance server until first crate wave finishes and schedules `due = t0 + 50`, then step 17 more ticks
        // so `due` is 33 ticks away (mid-interval!).
        while server_next_brawl_due.is_none() {
            step_server_brawl(&mut server_battle, &mut server_next_brawl_due);
            assert!(server_battle.tick() < 500, "first crate wave must complete");
        }
        let scheduled_due = server_next_brawl_due.unwrap();
        for _ in 0..17 {
            step_server_brawl(&mut server_battle, &mut server_next_brawl_due);
        }
        assert_eq!(server_next_brawl_due, Some(scheduled_due));
        assert!(server_battle.tick() < scheduled_due);

        // Client joins/resyncs mid-brawl via `encode_state_snapshot_ext(..., Some(scheduled_due))`.
        let mut client = NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws", "brawl-due", "P1", SeatRole::Human, None);
        let _ = client.drain_outbound();
        client
            .on_ws_binary(&ServerMsg::MatchStart(start_info).encode(), 0.0)
            .unwrap();

        let snap_ext = tank_net::encode_state_snapshot_ext(
            server_battle.tick(),
            server_battle.to_state_bytes(),
            server_next_brawl_due,
        );
        client.on_ws_binary(&snap_ext, 100.0).unwrap();

        // Drive past `scheduled_due` (+10 ticks) and verify checksum remains 100% aligned across the extra crate spawn!
        let end_tick = scheduled_due + 10;
        while server_battle.tick() < end_tick {
            let tick = step_server_brawl(&mut server_battle, &mut server_next_brawl_due);
            let tb = ServerMsg::TickBroadcast(TickFrame {
                tick,
                inputs: vec![0, 0],
                server_checksum: Some(server_battle.state_checksum()),
            });
            client.on_ws_binary(&tb.encode(), tick as f64 * 40.0).unwrap();
            assert!(
                !client.desync_detected(),
                "client desynced at brawl tick {tick} (scheduled_due={scheduled_due})"
            );
            assert_eq!(
                client.battle().unwrap().state_checksum(),
                server_battle.state_checksum()
            );
        }
    }

    #[test]
    fn auto_room_plan_aborts_when_human_replaces_bot_on_same_team_and_reconnect_token_hygiene() {
        let cfg = RoomConfig {
            max_tanks: 4,
            brawl_mode: false,
            large_maze: true,
            team_2v2: false,
            ..RoomConfig::default()
        };
        let plan = AutoRoomPlan {
            config: cfg,
            bot_kinds: vec![1, 0, 2],
            target_teams: Some(vec![Some(0), Some(0), Some(1), Some(1)]),
        };

        let mut client = NetClient::new();
        client.connect(
            "ws://127.0.0.1:18080/ws",
            "race-room",
            "HostP1",
            SeatRole::Human,
            Some(plan.clone()),
        );
        let _ = client.drain_outbound();

        let welcome = ServerMsg::Welcome {
            client_id: 1,
            reconnect_token: 0x7788,
            your_slot: Some(0),
            is_host: true,
            room_id: "race-room".to_string(),
            config: RoomConfig::default(),
            seats: vec![make_seat(0, true, SeatRole::Human, "HostP1", None)],
        };
        client.on_ws_binary(&welcome.encode(), 10.0).unwrap();
        let _ = client.drain_outbound();

        // All 4 seats initially filled with expected roles -> sends SetTeams.
        let all_bots_seated = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: cfg,
            seats: vec![
                make_seat(0, true, SeatRole::Human, "HostP1", None),
                make_seat(1, true, SeatRole::BotBridge, "Master4399", None),
                make_seat(2, true, SeatRole::ServerLaika, "Laika", None),
                make_seat(3, true, SeatRole::BotBridge, "Sniper", None),
            ],
        };
        client.on_ws_binary(&all_bots_seated.encode(), 30.0).unwrap();
        let set_teams_msgs = decode_sent_client_msgs(&client.drain_outbound());
        assert_eq!(set_teams_msgs.len(), 1);
        assert!(matches!(
            set_teams_msgs[0],
            ClientMsg::HostCommand(HostAction::SetTeams { len: 4, .. })
        ));
        assert!(client.has_auto_plan());

        // Race: `Master4399` leaves slot 1 and a second human `P2` joins slot 1 on the SAME team `Some(0)`!
        let human_replaced_bot = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: cfg,
            seats: vec![
                make_seat(0, true, SeatRole::Human, "HostP1", Some(0)),
                make_seat(1, true, SeatRole::Human, "P2", Some(0)),
                make_seat(2, true, SeatRole::ServerLaika, "Laika", Some(1)),
                make_seat(3, true, SeatRole::BotBridge, "Sniper", Some(1)),
            ],
        };
        client
            .on_ws_binary(&human_replaced_bot.encode(), 50.0)
            .unwrap();

        let after_race_msgs = decode_sent_client_msgs(&client.drain_outbound());
        assert!(
            after_race_msgs.is_empty(),
            "must send ZERO StartMatch/StartMatchChecked when P2 replaces Master4399, got {after_race_msgs:?}"
        );
        assert!(!client.has_auto_plan());
        assert_eq!(
            client.last_error(),
            Some("房间座位变化（有其他玩家加入或替换 Bot），已取消自动开局")
        );

        // Also verify config alteration aborts AutoRoomPlan cleanly.
        let mut cfg_client = NetClient::new();
        cfg_client.connect(
            "ws://127.0.0.1:18080/ws",
            "cfg-race",
            "HostP1",
            SeatRole::Human,
            Some(plan),
        );
        let _ = cfg_client.drain_outbound();
        cfg_client.on_ws_binary(&welcome.encode(), 10.0).unwrap();
        let _ = cfg_client.drain_outbound();
        let mut altered_cfg = cfg;
        altered_cfg.brawl_mode = true;
        let mutated_lobby = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: altered_cfg,
            seats: vec![
                make_seat(0, true, SeatRole::Human, "HostP1", None),
                make_seat(1, true, SeatRole::BotBridge, "Master4399", None),
                make_seat(2, true, SeatRole::ServerLaika, "Laika", None),
                make_seat(3, true, SeatRole::BotBridge, "Sniper", None),
            ],
        };
        cfg_client.on_ws_binary(&mutated_lobby.encode(), 25.0).unwrap();
        assert!(cfg_client.drain_outbound().is_empty());
        assert!(!cfg_client.has_auto_plan());
        assert_eq!(
            cfg_client.last_error(),
            Some("房间规则已被改动，已取消自动开局")
        );

        // Reconnect token hygiene (`A5`): unexpected drop keeps token; Connecting Error, URL/room switch, or explicit disconnect clears it.
        assert_eq!(client.reconnect_token(), Some(0x7788));
        client.on_ws_closed("network drop");
        assert_eq!(client.reconnect_token(), Some(0x7788));

        // Reconnecting to same (ws_url, room_id) without auto_plan preserves token, then Error while Connecting clears it.
        client.connect(
            "ws://127.0.0.1:18080/ws",
            "race-room",
            "HostP1",
            SeatRole::Human,
            None,
        );
        assert_eq!(client.reconnect_token(), Some(0x7788));
        client
            .on_ws_binary(
                &ServerMsg::Error {
                    code: 404,
                    message: "token expired".into(),
                }
                .encode(),
                60.0,
            )
            .unwrap();
        assert_eq!(client.reconnect_token(), None);

        // Explicit user `disconnect()` and `ws_url` change also clear token.
        client.set_reconnect_token(Some(0x9999));
        client.connect(
            "ws://10.0.0.9:18080/ws",
            "race-room",
            "HostP1",
            SeatRole::Human,
            None,
        );
        assert_eq!(client.reconnect_token(), None);
        client.set_reconnect_token(Some(0xAAAA));
        client.disconnect();
        assert_eq!(client.reconnect_token(), None);
    }
}

#[cfg(test)]
mod mode_sync_tests {
    use super::*;
    use tank_core::MatchMode;
    use crate::session::{DuelPreset,GameSession,MatchSetup};
    use crate::painter::Viewport;
    #[test]
    fn t12_local_net_authority_delayed_snapshot_and_next_round_lockstep(){
        let vp=Viewport::from_backing_pixels(712,490);
        for mode in [MatchMode::Classic,MatchMode::Brawl,MatchMode::ItemSame,MatchMode::ItemDifferent]{
            let cfg=RoomConfig{mode,..Default::default()};
            let mut c=NetClient::new();
            let mut s=GameSession::new(4399,None);
            let mut setup=MatchSetup::from_preset(DuelPreset::LocalTwo,false,false,5,4399);
            setup.mode=mode;s.start_match(setup);
            let info=MatchStartInfo{seed:4399,tank_count:2,fixed_maze:None,options:cfg.to_battle_options(),
                seat_names:vec![],your_slot:Some(0),mode,brawl_mode:false,spread_spawns:false,team_2v2:false};
            c.on_ws_binary(&ServerMsg::MatchStart(info).encode(),0.).unwrap();
            let mut authority=Battle::new_configured_round(2,cfg.to_battle_options(),None,4399,false,false).unwrap();
            authority.start_mode(mode,4399,0);
            let mut delayed=vec![];
            for tick in 1..=126 {
                authority.step(&[TankInput::default();2]).unwrap();
                c.on_ws_binary(&ServerMsg::TickBroadcast(TickFrame{tick,inputs:vec![0;2],server_checksum:Some(authority.state_checksum())}).encode(),tick as f64*40.).unwrap();
                s.step_ticks_exact(1,vp);
                for actual in [c.battle().unwrap(),s.battle()] {
                    assert_eq!(actual.to_state_bytes(),authority.to_state_bytes(),"{mode:?}/{tick}");
                    assert_eq!(actual.last_events(),authority.last_events());
                }
                if tick==74 {delayed=ServerMsg::StateSnapshot{tick,state_bytes:authority.to_state_bytes()}.encode();}
                if tick==75 {c.on_ws_binary(&delayed,3010.).unwrap();assert_eq!(c.battle().unwrap().tick(),75);}
                if tick==76 {
                    let next=mode.next();
                    let lobby=ServerMsg::LobbyUpdate{host_slot:Some(0),config:RoomConfig{mode:next,..cfg},seats:vec![]};
                    c.on_ws_binary(&lobby.encode(),3050.).unwrap();
                    authority.queue_mode(next,4399);s.queue_mode(next);
                    let snap=ServerMsg::StateSnapshot{tick,state_bytes:authority.to_state_bytes()}.encode();
                    c.on_ws_binary(&snap,3051.).unwrap();
                    assert_eq!(c.battle().unwrap().mode(),mode);
                    assert_eq!(c.battle().unwrap().next_mode(),next);
                }
            }
            authority.restart_round().unwrap();s.restart_round();
            c.on_ws_binary(&ServerMsg::StateSnapshot{tick:126,state_bytes:authority.to_state_bytes()}.encode(),5050.).unwrap();
            assert_eq!(s.battle().to_state_bytes(),authority.to_state_bytes());
            assert_eq!(c.battle().unwrap().to_state_bytes(),authority.to_state_bytes());
        }
    }
}

#[cfg(test)]
mod presentation_tests {
    use super::*;
    use crate::replay_player::ReplayPlayer;
    #[test]
    fn t13_human_readonly_role_reset_and_replay_seek_restore_remaining_ttl(){
        let mut client=NetClient::new();
        client.connect("ws://127.0.0.1:18080/ws","view","user",SeatRole::Spectator,None);
        let cfg=RoomConfig::default();
        client.on_ws_binary(&ServerMsg::MatchStart(MatchStartInfo{seed:78,tank_count:2,
            fixed_maze:None,options:cfg.to_battle_options(),seat_names:vec!["X".into(),"Y".into()],
            your_slot:None,mode:tank_core::MatchMode::Classic,brawl_mode:false,
            spread_spawns:false,team_2v2:false}).encode(),0.).unwrap();
        let thought = tank_core::DisplayEvent::Thought{slot:1,text:"visible".into(),remaining:50};
        let chat=NetTeamMsg{from:1,tick:0,text:"hello".into()};
        for tick in 1..=60 {
            let keys=if tick==60{vec![tank_core::encode_input(TankInput{forward:true,fire:true,..Default::default()}),0]}else{vec![0,0]};
            let raw=tank_net::encode_tick_display(&TickFrame{tick,inputs:keys,server_checksum:None},&[],
                if tick==1{std::slice::from_ref(&chat)}else{&[]},None,
                if tick==1{std::slice::from_ref(&thought)}else{&[]});
            client.on_ws_binary(&raw,40.*tick as f64).unwrap();
            if tick==25 {
                assert_eq!(client.display().thought(1,25),Some("visible"));
                client.flush_partial_replay_for_unload().unwrap();
            }
        }
        let (_,raw)=client.flush_partial_replay_for_unload().unwrap();
        let replay=tank_core::TtrepReplay::decode(&raw).unwrap();
        let mut player=ReplayPlayer::from_decoded(replay).unwrap();
        for t in [35,0,25,26,9,35] {
            player.seek_to_tick(t);
            assert_eq!(player.display_at_current_tick().thought(1,u64::from(t)),(t<26).then_some("visible"));
        }
        assert_eq!(client.recent_team_msgs().len(),1);
        // Live keys are shown to formal spectators only, never to a player seat.
        assert_eq!(client.spectator_inputs().len(),2);
        assert!(client.spectator_inputs()[0].forward && client.spectator_inputs()[0].fire);
        client.role=SeatRole::Human;
        assert!(client.spectator_inputs().is_empty());
        client.on_ws_binary(&ServerMsg::Welcome{client_id:1,reconnect_token:5,your_slot:Some(0),is_host:false,
            room_id:"view".into(),config:cfg,seats:vec![]}.encode(),2500.).unwrap();
        assert!(client.recent_team_msgs().is_empty());
        assert!(client.display().thought(1,1).is_none());
        client.state=NetConnState::InMatch;
        assert!(!client.queue_team_say("no"));
    }
}
