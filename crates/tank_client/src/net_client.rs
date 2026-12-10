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
    decode_server_msg_ext, encode_client_input_ext, ClientMsg, HostAction, LobbySeat,
    MatchStartInfo, MouseAimInput, NetTeamMsg, RoomConfig, SeatRole, ServerMsg, TickFrame,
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

#[derive(Clone, Debug, PartialEq)]
enum AutoPlanStage {
    AwaitWelcome(AutoRoomPlan),
    AwaitBotsSeated {
        expected_occupied: usize,
        target_teams: Option<Vec<Option<u8>>>,
    },
    AwaitTeamsEchoed {
        expected_occupied: usize,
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
    reconnect_token: Option<u64>,
    room_config: RoomConfig,
    seats: Vec<LobbySeat>,
    seat_names: Vec<String>,
    rtt_ms: Option<u32>,
    desync_detected: bool,
    last_error: Option<String>,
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
    outbound: Vec<NetOutbound>,
    completed_replays: Vec<CompletedOnlineReplay>,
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
            outbound: Vec::new(),
            completed_replays: Vec::new(),
        }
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

    pub fn reconnect_token(&self) -> Option<u64> {
        self.reconnect_token
    }

    pub fn set_reconnect_token(&mut self, token: Option<u64>) {
        self.reconnect_token = token;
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

        if let Some(seat) = seat1 {
            seat.role == SeatRole::ServerLaika || starts_with_laika_ignore_case(&seat.name)
        } else {
            self.seat_names
                .get(1)
                .is_some_and(|name| starts_with_laika_ignore_case(name))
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

        if !self.room_id.is_empty() && self.room_id != clean_room {
            self.reconnect_token = None;
        }
        if auto_plan.is_some() {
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

        self.outbound.push(NetOutbound::Connect { ws_url: clean_url });
    }

    pub fn disconnect(&mut self) {
        self.flush_active_recorder(1);
        if self.state != NetConnState::Disconnected {
            self.outbound.push(NetOutbound::Disconnect);
        }
        self.state = NetConnState::Disconnected;
        self.your_slot = None;
        self.is_host = false;
        self.seats.clear();
        self.seat_names.clear();
        self.desync_detected = false;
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
        let (msg, mouse_aims, team_msgs) =
            decode_server_msg_ext(bytes).map_err(|e| format!("网络消息解码失败: {e}"))?;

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
                self.state = NetConnState::InLobby;
                self.reconnect_token = Some(reconnect_token);
                self.your_slot = your_slot;
                self.is_host = is_host;
                self.room_id = room_id;
                self.room_config = config;
                self.brawl_mode = config.brawl_mode;
                self.sync_seats(seats);
                self.handle_auto_plan_on_welcome();
            }
            ServerMsg::LobbyUpdate {
                host_slot,
                config,
                seats,
            } => {
                self.room_config = config;
                if self.state != NetConnState::InMatch {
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
                    self.handle_tick_broadcast(frame, &mouse_aims, team_msgs)?
                {
                    outputs.push(step_out);
                }
            }
            ServerMsg::StateSnapshot { tick, state_bytes } => {
                self.handle_state_snapshot(tick, &state_bytes)?;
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
            ServerMsg::Error { code, message } => {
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
        self.pending_say = None;
        self.last_say_sent_tick = None;
        self.last_ping_sent_ms = None;
        self.last_snapshot_req_tick = None;
        self.next_brawl_crate_tick = None;
        self.battle = None;
        self.interpolator = None;
        self.interp_elapsed_ms = 0.0;
        self.recorder = None;

        let trimmed = reason.trim();
        if !trimmed.is_empty() {
            self.last_error = Some(trimmed.to_string());
        }
    }

    pub fn send_local_input(&mut self, input: TankInput, mouse: Option<MouseAimInput>) {
        if self.state != NetConnState::InMatch
            || self.your_slot.is_none()
            || self.role == SeatRole::Spectator
        {
            return;
        }
        let (target_tick, client_checksum, in_team) = {
            let Some(battle) = &self.battle else {
                return;
            };
            let t = battle.tick();
            let cs = (t > 0 && t % CHECKSUM_REPORT_INTERVAL_TICKS == 0)
                .then(|| battle.state_checksum());
            let teamed = self
                .your_slot
                .and_then(|s| battle.team_of(usize::from(s)))
                .is_some();
            (t, cs, teamed)
        };
        let input_byte = encode_input_byte(input);

        let can_send_say = self.last_say_sent_tick.is_none_or(|prev| {
            target_tick >= prev.saturating_add(TEAM_SAY_COOLDOWN_TICKS)
        });
        let say = if can_send_say {
            let taken = self.pending_say.take();
            if let Some(ref clean) = taken {
                self.last_say_sent_tick = Some(target_tick);
                if in_team {
                    if let (Some(slot), Some(rec)) = (self.your_slot, self.recorder.as_mut()) {
                        rec.record_team_say(usize::from(slot), clean);
                    }
                }
            }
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

    pub fn host_request_start_match(
        &mut self,
        expected_occupied_teams: Option<&[Option<u8>]>,
    ) -> Result<(), String> {
        if !self.is_host {
            let err = String::from("只有房主可以开始对局");
            self.last_error = Some(err.clone());
            return Err(err);
        }
        let occ_seats: Vec<&LobbySeat> = self.seats.iter().filter(|s| s.occupied).collect();

        if let Some(expected) = expected_occupied_teams {
            if !(2..=8).contains(&expected.len()) {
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

        self.enqueue_host_action(HostAction::StartMatch { seed: None });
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

    fn enqueue_msg(&mut self, msg: &ClientMsg) {
        self.outbound.push(NetOutbound::SendBinary(msg.encode()));
    }

    fn enqueue_host_action(&mut self, action: HostAction) {
        self.enqueue_msg(&ClientMsg::HostCommand(action));
    }

    fn occupied_count(&self) -> usize {
        self.seats.iter().filter(|s| s.occupied).count()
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

        let initial_occupied = self.occupied_count();
        let expected_occupied = initial_occupied + plan.bot_kinds.len();
        if expected_occupied > 8 {
            self.last_error = Some(String::from(
                "自动建房总席位数超过 8 人上限，已阻止开局",
            ));
            return;
        }

        self.enqueue_host_action(HostAction::SetConfig(plan.config));
        for &bot_kind in &plan.bot_kinds {
            self.enqueue_host_action(HostAction::AddBot { bot_kind });
        }

        if plan.bot_kinds.is_empty() {
            self.advance_auto_plan_after_bots_seated(expected_occupied, plan.target_teams);
        } else {
            self.auto_stage = Some(AutoPlanStage::AwaitBotsSeated {
                expected_occupied,
                target_teams: plan.target_teams,
            });
        }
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
                expected_occupied,
                target_teams,
            } => {
                let occ = self.occupied_count();
                if occ < expected_occupied {
                    // Still waiting for remaining `AddBot` echoes from server.
                    self.auto_stage = Some(AutoPlanStage::AwaitBotsSeated {
                        expected_occupied,
                        target_teams,
                    });
                } else {
                    self.advance_auto_plan_after_bots_seated(expected_occupied, target_teams);
                }
            }
            AutoPlanStage::AwaitTeamsEchoed {
                expected_occupied,
                expected_teams,
            } => {
                let occ_seats: Vec<&LobbySeat> =
                    self.seats.iter().filter(|s| s.occupied).collect();
                if occ_seats.len() != expected_occupied {
                    self.last_error = Some(String::from(
                        "队伍表人数与在座人数不一致，已阻止开局以免退化为混战",
                    ));
                    return;
                }
                let all_matched = occ_seats
                    .iter()
                    .zip(expected_teams.iter())
                    .all(|(seat, &exp)| seat.team == exp);
                if all_matched {
                    self.enqueue_host_action(HostAction::StartMatch { seed: None });
                } else {
                    // Wait for the server's `SetTeams` LobbyUpdate echo.
                    self.auto_stage = Some(AutoPlanStage::AwaitTeamsEchoed {
                        expected_occupied,
                        expected_teams,
                    });
                }
            }
        }
    }

    fn advance_auto_plan_after_bots_seated(
        &mut self,
        expected_occupied: usize,
        target_teams: Option<Vec<Option<u8>>>,
    ) {
        let occ_seats: Vec<&LobbySeat> = self.seats.iter().filter(|s| s.occupied).collect();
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
                    expected_occupied,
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
                        expected_occupied,
                        expected_teams: vec![None; expected_occupied],
                    });
                } else {
                    self.enqueue_host_action(HostAction::StartMatch { seed: None });
                }
            }
        }
    }

    fn handle_match_start(&mut self, info: MatchStartInfo) -> Result<(), String> {
        self.flush_active_recorder(1);
        self.auto_stage = None;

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
                current_tick >= last.saturating_add(SNAPSHOT_REQ_COOLDOWN_TICKS)
            }) {
                self.last_snapshot_req_tick = Some(current_tick);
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
        let events = battle.last_events().to_vec();

        // 4. Handle round transitions & post-step `brawl_mode` extra crate cadence (`room.rs:1851-1885`).
        let round_changed = battle.round_number() != prev_round;
        if !round_changed
            && self.brawl_mode
            && battle.phase() == RoundPhase::Playing
            && battle.first_crate_wave_done()
        {
            match self.next_brawl_crate_tick {
                None => {
                    self.next_brawl_crate_tick =
                        Some(new_tick.saturating_add(BRAWL_CRATE_INTERVAL_TICKS));
                }
                Some(due) if new_tick >= due => {
                    let _ = battle.debug_spawn_crate();
                    if let Some(rec) = self.recorder.as_mut() {
                        rec.record_post_brawl_crate();
                    }
                    self.next_brawl_crate_tick =
                        Some(new_tick.saturating_add(BRAWL_CRATE_INTERVAL_TICKS));
                }
                Some(_) => {}
            }
        }

        // 5. Advance client interpolator & verify server checksum.
        let actual_checksum = battle.state_checksum();
        if let Some(interp) = self.interpolator.as_mut() {
            interp.advance(battle);
        } else {
            self.interpolator = Some(Interpolator::new(battle));
        }
        self.interp_elapsed_ms = 0.0;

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

        if round_changed {
            self.flush_active_recorder(1);
            self.next_brawl_crate_tick = None;
            self.last_say_sent_tick = None;
            if let Some(b) = &self.battle {
                self.recorder = Some(RoundRecorder::start(
                    b,
                    self.match_seed,
                    self.match_fixed_maze,
                    self.seat_names.clone(),
                ));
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

    fn handle_state_snapshot(&mut self, _tick: u64, state_bytes: &[u8]) -> Result<(), String> {
        let restored = Battle::from_state_bytes(state_bytes)
            .map_err(|e| format!("权威状态快照解码失败: {e}"))?;

        self.state = NetConnState::InMatch;
        self.desync_detected = false;
        self.last_snapshot_req_tick = None;

        let prev_meta = self.battle.as_ref().map(|b| (b.round_number(), b.tick()));
        let same_tick_and_round =
            prev_meta == Some((restored.round_number(), restored.tick()));

        if same_tick_and_round && self.interpolator.is_some() {
            if let Some(interp) = self.interpolator.as_mut() {
                interp.refresh_sandbox(&restored);
            }
            if self
                .recorder
                .as_ref()
                .is_some_and(|rec| rec.total_ticks() == 0)
            {
                self.recorder = Some(RoundRecorder::start(
                    &restored,
                    self.match_seed,
                    self.match_fixed_maze,
                    self.seat_names.clone(),
                ));
            }
            self.battle = Some(restored);
        } else {
            if prev_meta.is_some_and(|(prev_r, _)| prev_r != restored.round_number()) {
                self.flush_active_recorder(1);
                self.next_brawl_crate_tick = None;
                self.last_say_sent_tick = None;
            }
            self.interpolator = Some(Interpolator::new(&restored));
            self.recorder = Some(RoundRecorder::start(
                &restored,
                self.match_seed,
                self.match_fixed_maze,
                self.seat_names.clone(),
            ));
            self.interp_elapsed_ms = 0.0;
            self.battle = Some(restored);
        }
        Ok(())
    }

    fn flush_active_recorder(&mut self, min_ticks: u32) {
        let Some(rec) = self.recorder.take() else {
            return;
        };
        let Some(replay) = rec.build_replay(min_ticks) else {
            return;
        };
        let Ok(bytes) = replay.encode() else {
            return;
        };
        let room_tag = if self.room_id.is_empty() {
            "room"
        } else {
            self.room_id.as_str()
        };
        self.completed_replays.push(CompletedOnlineReplay {
            replay,
            bytes,
            tag: format!("online_{room_tag}"),
        });
        if self.completed_replays.len() > MAX_COMPLETED_ONLINE_REPLAYS {
            let excess = self.completed_replays.len() - MAX_COMPLETED_ONLINE_REPLAYS;
            self.completed_replays.drain(0..excess);
        }
    }
}

fn starts_with_laika_ignore_case(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("laika"))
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
mod tests {
    use super::*;
    use tank_core::ReplayActionKind;
    use tank_net::{decode_client_msg_ext, encode_tick_broadcast_ext};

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

        // Must ONLY emit SetConfig + 3 AddBot commands — ZERO SetTeams and ZERO StartMatch!
        let step1_msgs = decode_sent_client_msgs(&client.drain_outbound());
        assert_eq!(
            step1_msgs,
            vec![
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

        // 4. Final LobbyUpdate echoing matching `seat.team` on all 4 seats -> NOW sends StartMatch!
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
        assert_eq!(
            step4_msgs,
            vec![ClientMsg::HostCommand(HostAction::StartMatch { seed: None })]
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
            !sent.iter().any(|m| matches!(m, ClientMsg::HostCommand(HostAction::StartMatch { .. }))),
            "must send 0 StartMatch when target_teams count mismatches occupied seats"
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
        client.connect("ws://127.0.0.1:18080/ws", "t4-room", "Red1", SeatRole::Human, None);
        let _ = client.drain_outbound();

        let welcome = ServerMsg::Welcome {
            client_id: 1,
            reconnect_token: 7,
            your_slot: Some(0),
            is_host: true,
            room_id: "t4-room".to_string(),
            config: cfg,
            seats: vec![
                make_seat(0, true, SeatRole::Human, "Red1", Some(0)),
                make_seat(1, true, SeatRole::Human, "Red2", Some(0)),
                make_seat(2, true, SeatRole::ServerLaika, "Blue1", Some(1)),
                make_seat(3, true, SeatRole::ServerLaika, "Blue2", Some(1)),
            ],
        };
        client.on_ws_binary(&welcome.encode(), 0.0).unwrap();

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
            brawl_mode: false,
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
            let broadcast = encode_tick_broadcast_ext(
                &TickFrame {
                    tick,
                    inputs: vec![0, 0, 0, 0],
                    server_checksum: None,
                },
                &[],
                &incoming_msgs,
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
        assert!(decoded.tick_actions.iter().any(|act| {
            act.tick == 0
                && act.kind
                    == ReplayActionKind::TeamSay {
                        slot: 1,
                        text: "收到，中路掩护".to_string(),
                    }
        }));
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
            brawl_mode: false,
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
}
