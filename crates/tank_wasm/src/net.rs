//! Mode 3: WebSocket Online Multiplayer (`tank_net` Binary Protocol Bridge).

use tank_core::{Battle, Hit, RenderSnapshot, TankInput, TeamPing, TeamPingBoard};
use tank_net::{
    decode_input_byte, ClientMsg, HostAction, LobbySeat, RoomConfig, SeatRole, ServerMsg,
};

use crate::json::{serialize_render_snapshot, JsonWriter};

#[derive(Default)]
pub struct NetSession {
    room_id: String,
    client_id: u32,
    your_slot: Option<u8>,
    is_host: bool,
    config: RoomConfig,
    seats: Vec<LobbySeat>,
    in_match: bool,
    battle: Option<Battle>,
    bot_names: Vec<String>,
    ping_board: TeamPingBoard,
    last_frame_tick: Option<u64>,
    desync_detected: bool,
    snap_buf: Option<RenderSnapshot>,
    hits_buf: Vec<Hit>,
}

fn opt_team_from_u32(team: u32) -> Option<u8> {
    if (1..=4).contains(&team) {
        Some(team as u8)
    } else {
        None
    }
}

fn seat_role_from_u32(role: u32) -> SeatRole {
    match role {
        0 => SeatRole::Human,
        1 => SeatRole::BotBridge,
        2 => SeatRole::ServerLaika,
        _ => SeatRole::Spectator,
    }
}

impl NetSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn battle(&self) -> Option<&Battle> {
        self.battle.as_ref()
    }

    pub fn encode_join(room_id: &str, player_name: &str, role: u32, team: u32) -> Vec<u8> {
        ClientMsg::JoinRoom {
            room_id: room_id.to_string(),
            player_name: player_name.to_string(),
            role: seat_role_from_u32(role),
            preferred_team: opt_team_from_u32(team),
        }
        .encode()
    }

    pub fn encode_configure_seat(team: u32, ready: bool) -> Vec<u8> {
        ClientMsg::ConfigureSeat {
            team: opt_team_from_u32(team),
            ready,
        }
        .encode()
    }

    pub fn encode_host_add_laika(team: u32) -> Vec<u8> {
        ClientMsg::HostCommand(HostAction::AddLaika {
            team: opt_team_from_u32(team),
        })
        .encode()
    }

    pub fn encode_host_remove_laika() -> Vec<u8> {
        ClientMsg::HostCommand(HostAction::RemoveLaika).encode()
    }

    pub fn encode_host_start(seed: u64, has_seed: bool) -> Vec<u8> {
        ClientMsg::HostCommand(HostAction::StartMatch {
            seed: has_seed.then_some(seed),
        })
        .encode()
    }

    pub fn encode_host_restart() -> Vec<u8> {
        ClientMsg::HostCommand(HostAction::RestartRound).encode()
    }

    pub fn encode_input(&self, tick: u64, input_byte: u8, include_checksum: bool) -> Vec<u8> {
        let client_checksum = if include_checksum {
            self.battle.as_ref().map(Battle::state_checksum)
        } else {
            None
        };
        ClientMsg::InputTick {
            tick,
            input_byte: input_byte & 0x1F,
            ping: None,
            client_checksum,
        }
        .encode()
    }

    pub fn encode_request_snapshot(from_tick: u64) -> Vec<u8> {
        ClientMsg::RequestSnapshot { from_tick }.encode()
    }

    pub fn encode_ping(client_time_ms: u64) -> Vec<u8> {
        ClientMsg::Ping { client_time_ms }.encode()
    }

    /// Decodes a binary `ServerMsg` frame, updates internal mirror state, and returns a JSON event summary.
    pub fn on_server_msg(&mut self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let msg = ServerMsg::decode(bytes).map_err(|e| format!("ServerMsg decode error: {e}"))?;
        let mut w = JsonWriter::with_capacity(512);
        w.ch('{');

        match msg {
            ServerMsg::Welcome {
                room_id,
                client_id,
                your_slot,
                is_host,
                config,
            } => {
                self.room_id = room_id.clone();
                self.client_id = client_id;
                self.your_slot = your_slot;
                self.is_host = is_host;
                self.config = config;

                w.key("type");
                w.str("welcome");
                w.comma();
                w.key("room_id");
                w.str(&room_id);
                w.comma();
                w.key("client_id");
                w.u32(client_id);
                w.comma();
                w.key("your_slot");
                w.opt_u8(your_slot);
                w.comma();
                w.key("is_host");
                w.bool(is_host);
                w.comma();
                w.key("config");
                w.write_room_config(config);
            }

            ServerMsg::LobbyUpdate {
                room_id,
                seats,
                in_match,
                config,
            } => {
                self.room_id = room_id.clone();
                self.in_match = in_match;
                self.config = config;
                self.seats = seats.clone();
                if self.bot_names.is_empty() && !seats.is_empty() {
                    let max_slot = seats.iter().map(|s| usize::from(s.slot) + 1).max().unwrap_or(0);
                    let mut names = vec![String::new(); max_slot];
                    for s in &seats {
                        if let Some(dst) = names.get_mut(usize::from(s.slot)) {
                            *dst = s.name.clone();
                        }
                    }
                    self.bot_names = names;
                }

                w.key("type");
                w.str("lobby");
                w.comma();
                w.key("room_id");
                w.str(&room_id);
                w.comma();
                w.key("in_match");
                w.bool(in_match);
                w.comma();
                w.key("config");
                w.write_room_config(config);
                w.comma();
                w.key("seats");
                w.ch('[');
                for (i, s) in seats.iter().enumerate() {
                    if i > 0 {
                        w.comma();
                    }
                    w.write_lobby_seat(s);
                }
                w.ch(']');
            }

            ServerMsg::MatchStart(info) => {
                let tank_count = usize::from(info.tank_count);
                let battle = Battle::new_random_round_with_options(
                    tank_count,
                    info.options,
                    Some(info.maze),
                    info.seed,
                )
                .map_err(|e| format!("MatchStart battle init failed: {e}"))?;

                let snap = battle.snapshot();
                self.your_slot = info.your_slot;
                self.in_match = true;
                self.desync_detected = false;
                self.last_frame_tick = None;
                self.ping_board = TeamPingBoard::new();
                self.bot_names = if info.bot_names.len() >= tank_count {
                    info.bot_names[..tank_count].to_vec()
                } else {
                    let mut v = info.bot_names.clone();
                    for slot in v.len()..tank_count {
                        v.push(format!("P{}", slot + 1));
                    }
                    v
                };
                self.snap_buf = Some(snap);
                self.battle = Some(battle);

                w.key("type");
                w.str("match_started");
                w.comma();
                w.key("seed");
                w.hex_u64(info.seed);
                w.comma();
                w.key("tank_count");
                w.u8(info.tank_count);
                w.comma();
                w.key("your_slot");
                w.opt_u8(info.your_slot);
                w.comma();
                w.key("names");
                w.ch('[');
                for (i, n) in self.bot_names.iter().enumerate() {
                    if i > 0 {
                        w.comma();
                    }
                    w.str(n);
                }
                w.ch(']');
            }

            ServerMsg::TickBroadcast(frame) => {
                let mut need_snapshot = false;
                let mut desync = false;
                let mut battle_tick = 0u64;
                let mut round = 0u64;

                if let Some(battle) = self.battle.as_mut() {
                    let expected_n = battle.tanks().len();
                    let stale_after_snapshot =
                        self.last_frame_tick.is_none() && frame.tick <= battle.tick();
                    if stale_after_snapshot {
                        battle_tick = battle.tick();
                        round = battle.round_number();
                    } else {
                        let gap = self
                            .last_frame_tick
                            .is_some_and(|prev| frame.tick != prev.saturating_add(1))
                            || (self.last_frame_tick.is_none()
                                && battle.tick() > 0
                                && frame.tick != battle.tick().saturating_add(1));
                        if gap || frame.inputs.len() != expected_n {
                            need_snapshot = true;
                            desync = true;
                        } else {
                            self.ping_board.sync(battle.round_number(), battle.tick());
                            for &p in &frame.pings {
                                self.ping_board.push(TeamPing::from(p));
                            }
                            let inputs: Vec<TankInput> = frame
                                .inputs
                                .iter()
                                .copied()
                                .map(decode_input_byte)
                                .collect();
                            battle
                                .step_into(&inputs, &mut self.hits_buf)
                                .map_err(|e| format!("net tick step failed: {e}"))?;
                            self.last_frame_tick = Some(frame.tick);
                            battle_tick = battle.tick();
                            round = battle.round_number();

                            if let Some(server_cs) = frame.server_checksum {
                                let local_cs = battle.state_checksum();
                                if local_cs != server_cs {
                                    desync = true;
                                    need_snapshot = true;
                                }
                            }
                        }
                    }
                } else {
                    need_snapshot = true;
                }

                self.desync_detected = desync;

                w.key("type");
                w.str("tick");
                w.comma();
                w.key("tick");
                w.u64(frame.tick);
                w.comma();
                w.key("battle_tick");
                w.u64(battle_tick);
                w.comma();
                w.key("round");
                w.u64(round);
                w.comma();
                w.key("desync");
                w.bool(desync);
                w.comma();
                w.key("need_snapshot");
                w.bool(need_snapshot);
            }

            ServerMsg::StateSnapshot {
                tick,
                round,
                state_bytes,
                active_pings,
            } => {
                let battle = Battle::from_state_bytes(&state_bytes)
                    .map_err(|e| format!("StateSnapshot restore failed: {e}"))?;
                let checksum = battle.state_checksum();
                let tank_count = battle.tanks().len();
                if self.bot_names.len() < tank_count {
                    for slot in self.bot_names.len()..tank_count {
                        let from_seat = self
                            .seats
                            .iter()
                            .find(|s| usize::from(s.slot) == slot)
                            .map(|s| s.name.clone());
                        self.bot_names
                            .push(from_seat.unwrap_or_else(|| format!("P{}", slot + 1)));
                    }
                }
                self.ping_board = TeamPingBoard::new();
                self.ping_board.sync(battle.round_number(), battle.tick());
                for &p in &active_pings {
                    self.ping_board.push(TeamPing::from(p));
                }
                self.snap_buf = Some(battle.snapshot());
                self.battle = Some(battle);
                self.in_match = true;
                self.desync_detected = false;
                self.last_frame_tick = None;

                w.key("type");
                w.str("snapshot");
                w.comma();
                w.key("tick");
                w.u64(tick);
                w.comma();
                w.key("round");
                w.u64(round);
                w.comma();
                w.key("checksum");
                w.hex_u64(checksum);
            }

            ServerMsg::Pong {
                client_time_ms,
                server_tick,
            } => {
                w.key("type");
                w.str("pong");
                w.comma();
                w.key("client_time_ms");
                w.u64(client_time_ms);
                w.comma();
                w.key("server_tick");
                w.u64(server_tick);
            }

            ServerMsg::Error { code, message } => {
                w.key("type");
                w.str("error");
                w.comma();
                w.key("code");
                w.u32(u32::from(code));
                w.comma();
                w.key("message");
                w.str(&message);
            }
        }

        w.ch('}');
        Ok(w.into_bytes())
    }

    pub fn render_snapshot_json(&mut self) -> Option<Vec<u8>> {
        let battle = self.battle.as_ref()?;
        self.ping_board.sync(battle.round_number(), battle.tick());
        let snap = self
            .snap_buf
            .get_or_insert_with(|| battle.snapshot());
        battle.snapshot_into(snap);
        let checksum = snap.state_checksum();
        let viewer = self.your_slot.map(usize::from);
        let viewer_team = viewer.and_then(|s| battle.teams().get(s).copied().flatten());
        let pings: Vec<TeamPing> = match viewer {
            None => self.ping_board.all().to_vec(),
            Some(_) => match viewer_team {
                Some(t) => self
                    .ping_board
                    .all()
                    .iter()
                    .copied()
                    .filter(|p| p.team == t)
                    .collect(),
                None => Vec::new(),
            },
        };
        Some(serialize_render_snapshot(
            snap,
            viewer,
            &pings,
            battle.scores(),
            battle.teams(),
            &self.bot_names,
            checksum,
        ))
    }
}
