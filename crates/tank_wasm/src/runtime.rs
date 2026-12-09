//! Core stateful WASM runtime managing Mode 0 (Local), Mode 1 (Net), and Mode 2 (Replay + Takeover).

use std::collections::VecDeque;

use tank_ai::{LaikaBot, LaikaStatus, WorldThreats};
use tank_core::{
    Battle, BattleSettings, CrateSettings, EquipmentKind, Hit, MazeOptions, Point,
    ReplayActionKind, RoundPhase, RoundRecorder, TankInput, WeaponKind,
    BRAWL_CRATE_INTERVAL_TICKS,
};
use tank_net::{
    decode_input_byte, decode_server_msg_with_mouse, encode_client_input_with_mouse,
    encode_input_byte, ClientMsg, HostAction, LobbySeat, MouseAimInput, RoomConfig, SeatRole,
    ServerMsg,
};

use crate::json::{
    write_invalid_snapshot_json, write_net_event_json, write_render_snapshot_json,
    write_replay_info_json, NetEventView, ReplayInfoView,
};
use crate::tracker::FrameTracker;
use crate::ttrep::TtrepReplay;

const REPLAY_KEYFRAME_INTERVAL: u32 = 100;
const MIN_AUTO_REPLAY_TICKS: u32 = 25; // >= 1.0s
const MAX_PENDING_LOCAL_REPLAYS: usize = 8;

pub struct Engine {
    pub out_buf: Vec<u8>,
    json_buf: String,
    threats_scratch: WorldThreats,
    hits_scratch: Vec<Hit>,
    inputs_scratch: Vec<TankInput>,
    input_bytes_scratch: Vec<u8>,
    local_brawl_mode: bool,
    pending_local_replays: VecDeque<Vec<u8>>,
    local: Option<LocalSession>,
    net: NetSession,
    replay: ReplaySession,
}

impl Engine {
    pub fn new() -> Self {
        Self {
            out_buf: Vec::with_capacity(16 * 1024),
            json_buf: String::with_capacity(16 * 1024),
            threats_scratch: WorldThreats::new(),
            hits_scratch: Vec::with_capacity(16),
            inputs_scratch: Vec::with_capacity(8),
            input_bytes_scratch: Vec::with_capacity(8),
            local_brawl_mode: false,
            pending_local_replays: VecDeque::new(),
            local: None,
            net: NetSession::new(),
            replay: ReplaySession::new(),
        }
    }

    fn enqueue_local_replay(&mut self, bytes: Vec<u8>) {
        if self.pending_local_replays.len() >= MAX_PENDING_LOCAL_REPLAYS {
            self.pending_local_replays.pop_front();
        }
        self.pending_local_replays.push_back(bytes);
    }

    fn flush_active_local_recorder(&mut self, min_ticks: u32) {
        let encoded = self
            .local
            .as_ref()
            .and_then(|s| s.recorder.build_replay(min_ticks))
            .and_then(|rep| rep.encode().ok());
        if let Some(bytes) = encoded {
            self.enqueue_local_replay(bytes);
        }
    }

    pub fn local_take_finished_replay(&mut self) -> u32 {
        let Some(bytes) = self.pending_local_replays.pop_front() else {
            return 0;
        };
        self.write_out_bytes(&bytes)
    }

    pub fn local_flush_replay(&mut self) -> u32 {
        self.flush_active_local_recorder(MIN_AUTO_REPLAY_TICKS);
        if let Some(local) = self.local.as_mut() {
            local.recorder = RoundRecorder::start(
                &local.battle,
                local.seed,
                local.fixed_maze,
                local.names.clone(),
            );
        }
        self.local_take_finished_replay()
    }

    pub fn write_out_bytes(&mut self, bytes: &[u8]) -> u32 {
        self.out_buf.clear();
        self.out_buf.extend_from_slice(bytes);
        self.out_buf.len() as u32
    }

    pub fn commit_json_buf(&mut self) -> u32 {
        self.out_buf.clear();
        self.out_buf.extend_from_slice(self.json_buf.as_bytes());
        self.out_buf.len() as u32
    }

    // ---- Mode 0: Local 4399 Play ----

    pub fn local_new_configured(
        &mut self,
        seed: u64,
        tank_count: u32,
        ai_mask: u32,
        large_maze: u32,
        team_2v2: u32,
    ) -> u32 {
        let count = tank_count.clamp(2, 8) as usize;
        let settings = BattleSettings::default();
        let options = settings.with_crates(CrateSettings::default());
        let use_large_maze = large_maze != 0 || team_2v2 != 0;
        let fixed_maze = use_large_maze.then_some(MazeOptions {
            width: 10,
            height: 7,
            open_dead_ends: false,
        });
        let use_team_2v2 = team_2v2 != 0 && count == 4;
        let Ok(battle) = Battle::new_configured_round(
            count,
            options,
            fixed_maze,
            seed,
            use_large_maze,
            use_team_2v2,
        ) else {
            return 0;
        };
        let masked_ai = ai_mask & ((1u32 << count) - 1);
        let ai_total = masked_ai.count_ones();
        let mut ai_seen = 0u32;
        let mut bots = Vec::with_capacity(count);
        let mut names = Vec::with_capacity(count);
        for id in 0..count {
            if (masked_ai & (1u32 << id)) != 0 {
                ai_seen += 1;
                bots.push(Some(LaikaBot::new(id, settings).with_round_start_pause()));
                if ai_total == 1 {
                    names.push("Laika".to_string());
                } else {
                    names.push(format!("Laika {ai_seen}"));
                }
            } else {
                bots.push(None);
                names.push(format!("P{}", id + 1));
            }
        }
        self.flush_active_local_recorder(MIN_AUTO_REPLAY_TICKS);
        let prev_seq = self.local.as_ref().map_or(0, |s| s.tracker.event_seq);
        let brawl_mode = self
            .local
            .as_ref()
            .map_or(self.local_brawl_mode, |s| s.brawl_mode);
        self.local_brawl_mode = brawl_mode;
        let next_seq = prev_seq.wrapping_add(1);
        let tracker = FrameTracker::new(&battle, next_seq);
        let recorder = RoundRecorder::start(&battle, seed, fixed_maze, names.clone());
        let mut session = LocalSession {
            battle,
            settings,
            seed,
            fixed_maze,
            ai_mask: masked_ai,
            bots,
            names,
            tracker,
            brawl_mode,
            next_brawl_crate_tick: None,
            recorder,
        };
        if session.brawl_mode {
            session.apply_brawl_loadout();
            session.tracker = FrameTracker::new(&session.battle, next_seq);
        }
        self.local = Some(session);
        1
    }

    pub fn local_step(&mut self, p0_input: u8, p1_input: u8) -> u32 {
        self.local_step_3p(p0_input, p1_input, 0)
    }

    pub fn local_set_mouse_aim(&mut self, slot: u32, mode: u32, x: f64, y: f64) -> u32 {
        let Some(local) = self.local.as_mut() else {
            return 0;
        };
        let ok = apply_mouse_aim_to_battle(&mut local.battle, slot as usize, mode as u8, x, y);
        if ok != 0 {
            local
                .recorder
                .record_mouse_aim(slot as usize, mode as u8, x as f32, y as f32);
        }
        ok
    }

    pub fn local_step_3p(&mut self, p0_input: u8, p1_input: u8, p2_input: u8) -> u32 {
        let Some(local) = self.local.as_mut() else {
            return 0;
        };
        let count = local.battle.tanks().len();
        let has_ai = local.bots.iter().any(Option::is_some);
        let visible = if has_ai {
            let v = local.tracker.curr.visible_for(None);
            self.threats_scratch.update(local.battle.maze(), &v);
            Some(v)
        } else {
            None
        };

        self.inputs_scratch.clear();
        self.input_bytes_scratch.clear();
        for id in 0..count {
            let input = if let Some(bot) = local.bots.get_mut(id).and_then(Option::as_mut) {
                let vis = visible.as_ref().expect("visible snapshot created for AI");
                bot.input_with_world(local.battle.maze(), vis, &self.threats_scratch)
            } else if id == 0 {
                decode_input_byte(p0_input)
            } else if id == 1 {
                decode_input_byte(p1_input)
            } else if id == 2 {
                decode_input_byte(p2_input)
            } else {
                TankInput::default()
            };
            self.input_bytes_scratch.push(encode_input_byte(input));
            self.inputs_scratch.push(input);
        }

        let prev_round = local.battle.round_number();
        local.recorder.record_tick_inputs(&self.input_bytes_scratch);
        if local
            .battle
            .step_into(&self.inputs_scratch, &mut self.hits_scratch)
            .is_err()
        {
            return 0;
        }
        let mut finished_replay: Option<Vec<u8>> = None;
        if local.battle.round_number() != prev_round {
            finished_replay = local
                .recorder
                .build_replay(1)
                .and_then(|rep| rep.encode().ok());
            local.recorder = RoundRecorder::start(
                &local.battle,
                local.seed,
                local.fixed_maze,
                local.names.clone(),
            );
            if local.brawl_mode {
                local.apply_brawl_loadout();
            }
        } else if local.brawl_mode
            && local.battle.phase() == RoundPhase::Playing
            && local.battle.first_crate_wave_done()
        {
            let cur_tick = local.battle.tick();
            match local.next_brawl_crate_tick {
                None => {
                    // 第一波自然刷箱完成后才开始计时，避免第一波当帧瞬间叠加成 2 个箱子。
                    local.next_brawl_crate_tick =
                        Some(cur_tick.saturating_add(BRAWL_CRATE_INTERVAL_TICKS));
                }
                Some(due) if cur_tick >= due => {
                    // 即使 debug_spawn_crate() 找格失败返回 false，也可能推进了 RNG，必须无条件录像。
                    let _ = local.battle.debug_spawn_crate();
                    local.recorder.record_post_brawl_crate();
                    local.next_brawl_crate_tick =
                        Some(cur_tick.saturating_add(BRAWL_CRATE_INTERVAL_TICKS));
                }
                Some(_) => {}
            }
        }
        local.tracker.advance(&local.battle, &self.inputs_scratch);
        if let Some(bytes) = finished_replay {
            self.enqueue_local_replay(bytes);
        }
        1
    }

    pub fn local_restart_round(&mut self) -> u32 {
        self.flush_active_local_recorder(MIN_AUTO_REPLAY_TICKS);
        let Some(local) = self.local.as_mut() else {
            return 0;
        };
        if local.battle.restart_round().is_err() {
            return 0;
        }
        for (id, slot) in local.bots.iter_mut().enumerate() {
            if slot.is_some() {
                *slot = Some(LaikaBot::new(id, local.settings).with_round_start_pause());
            }
        }
        if local.brawl_mode {
            local.apply_brawl_loadout();
        } else {
            local.next_brawl_crate_tick = None;
        }
        local.recorder = RoundRecorder::start(
            &local.battle,
            local.seed,
            local.fixed_maze,
            local.names.clone(),
        );
        local.tracker.reset_to(&local.battle);
        1
    }

    pub fn local_set_teams(&mut self, teams: &[u8]) -> u32 {
        let Some(local) = self.local.as_mut() else {
            return 0;
        };
        let count = local.battle.tanks().len();
        if teams.is_empty() {
            local.battle.clear_custom_teams();
            local.tracker.refresh_sandbox(&local.battle);
            local.recorder = RoundRecorder::start(
                &local.battle,
                local.seed,
                local.fixed_maze,
                local.names.clone(),
            );
            return 1;
        }
        if teams.len() != count {
            return 0;
        }
        let mut distinct: Vec<u8> = teams.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        if distinct.len() == count {
            // Every tank on its own team = pure FFA.
            local.battle.clear_custom_teams();
        } else if distinct.len() >= 2 {
            if local.battle.set_custom_teams(teams).is_err() {
                return 0;
            }
        } else {
            return 0;
        }
        local.tracker.refresh_sandbox(&local.battle);
        local.recorder = RoundRecorder::start(
            &local.battle,
            local.seed,
            local.fixed_maze,
            local.names.clone(),
        );
        1
    }

    pub fn local_set_brawl(&mut self, enabled: u32) -> u32 {
        let enable = enabled != 0;
        self.local_brawl_mode = enable;
        let Some(local) = self.local.as_mut() else {
            return 1;
        };
        local.brawl_mode = enable;
        if enable {
            local.apply_brawl_loadout();
            local.tracker.refresh_sandbox(&local.battle);
        }
        1
    }

    #[cfg(test)]
    pub fn local_brawl_shield_enabled(&self) -> Option<bool> {
        self.local.as_ref().map(|_| false)
    }

    #[cfg(test)]
    pub fn local_brawl_mode_enabled(&self) -> Option<bool> {
        self.local.as_ref().map(|s| s.brawl_mode)
    }

    pub fn local_spawn_crate(&mut self) -> u32 {
        let Some(local) = self.local.as_mut() else {
            return 0;
        };
        let spawned = local.battle.debug_spawn_crate();
        // debug_spawn_crate() 尝试找格时即使返回 false 也可能消耗 RNG，必须无条件记录以防回放失步。
        local.recorder.record_pre_action(ReplayActionKind::SpawnCrate);
        if !spawned {
            return 0;
        }
        local.tracker.refresh_sandbox(&local.battle);
        1
    }

    pub fn local_set_weapon(&mut self, slot: u32, weapon_id: u32) -> u32 {
        let Some(local) = self.local.as_mut() else {
            return 0;
        };
        let Some(weapon) = map_weapon_id(weapon_id) else {
            return 0;
        };
        let id = slot as usize;
        if !local.battle.debug_set_weapon(id, weapon) {
            return 0;
        }
        local.recorder.record_pre_action(ReplayActionKind::SetWeapon {
            slot: id as u8,
            weapon_id: weapon_id as u8,
        });
        if let Some(Some(bot)) = local.bots.get_mut(id) {
            bot.reset_loadout();
        }
        local.tracker.refresh_sandbox(&local.battle);
        1
    }

    pub fn local_set_equipment(&mut self, slot: u32, equip_id: u32) -> u32 {
        let Some(local) = self.local.as_mut() else {
            return 0;
        };
        let equip = match equip_id {
            0 => None,
            1 => Some(EquipmentKind::Shield),
            2 => Some(EquipmentKind::ElToro),
            _ => return 0,
        };
        let id = slot as usize;
        if equip == Some(EquipmentKind::ElToro) {
            // 蛮牛冲锋占用主开火键：调试切换时自动切回普通弹，避免手持特殊武器时点击“公牛冲锋”静默失效。
            if !local.battle.debug_set_weapon(id, WeaponKind::Bullet) {
                return 0;
            }
        }
        if equip.is_some() {
            // 先清空再重装，确保重复点击“能量护盾/公牛冲锋”也能刷新满耐久装备。
            let _ = local.battle.set_equipment(id, None);
        }
        if !local.battle.set_equipment(id, equip) {
            return 0;
        }
        local
            .recorder
            .record_pre_action(ReplayActionKind::SetEquipment {
                slot: id as u8,
                equip_id: equip_id as u8,
            });
        if let Some(Some(bot)) = local.bots.get_mut(id) {
            bot.reset_loadout();
        }
        local.tracker.refresh_sandbox(&local.battle);
        1
    }

    // ---- Mode 1: Online 4399 Multiplayer ----

    pub fn net_reset(&mut self) {
        let seq = self.net.next_event_seq;
        self.net = NetSession::new();
        self.net.next_event_seq = seq;
    }

    pub fn net_encode_join(
        &mut self,
        room_id: String,
        player_name: String,
        role: u8,
        has_token: u8,
        reconnect_token: u64,
    ) -> u32 {
        let role = match role {
            0 => SeatRole::Human,
            1 => SeatRole::BotBridge,
            2 => SeatRole::ServerLaika,
            3 => SeatRole::Spectator,
            _ => SeatRole::Human,
        };
        let bytes = ClientMsg::JoinRoom {
            room_id,
            player_name,
            role,
            reconnect_token: (has_token != 0).then_some(reconnect_token),
        }
        .encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_set_ready(&mut self, ready: u8) -> u32 {
        let bytes = ClientMsg::SetReady { ready: ready != 0 }.encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_host_add_laika(&mut self) -> u32 {
        let bytes = ClientMsg::HostCommand(HostAction::AddLaika).encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_host_add_bot(&mut self, bot_kind: u8) -> u32 {
        let bytes = ClientMsg::HostCommand(HostAction::AddBot { bot_kind }).encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_host_remove_laika(&mut self) -> u32 {
        let bytes = ClientMsg::HostCommand(HostAction::RemoveLaika).encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_host_start(&mut self, has_seed: u8, seed: u64) -> u32 {
        let bytes = ClientMsg::HostCommand(HostAction::StartMatch {
            seed: (has_seed != 0).then_some(seed),
        })
        .encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_host_restart(&mut self) -> u32 {
        let bytes = ClientMsg::HostCommand(HostAction::RestartRound).encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_host_config(
        &mut self,
        max_tanks: u8,
        max_bullets: u8,
        brawl_mode: u8,
        large_maze: u8,
        team_2v2: u8,
    ) -> u32 {
        let mut cfg = self.net.config;
        cfg.max_tanks = max_tanks.clamp(2, 8);
        cfg.max_bullets = max_bullets.min(10);
        cfg.brawl_mode = brawl_mode != 0;
        cfg.large_maze = large_maze != 0;
        cfg.team_2v2 = team_2v2 != 0;
        let bytes = ClientMsg::HostCommand(HostAction::SetConfig(cfg)).encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_host_set_teams(&mut self, raw: &[u8]) -> u32 {
        let n = raw.len().min(8);
        let mut teams = [0u8; 8];
        teams[..n].copy_from_slice(&raw[..n]);
        let bytes = ClientMsg::HostCommand(HostAction::SetTeams {
            len: n as u8,
            teams,
        })
        .encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_input(&mut self, input_byte: u8) -> u32 {
        self.net_encode_input_mouse(input_byte, 0, 0.0, 0.0)
    }

    pub fn net_encode_input_mouse(&mut self, input_byte: u8, mode: u32, x: f64, y: f64) -> u32 {
        let (tick, client_checksum) = match &self.net.battle {
            Some(b) => {
                // P1-01: 校验和对应当前已推进完成的 b.tick()，与服务端 lookup_checksum(tick) 严格对齐。
                let state_tick = b.tick();
                let cs = (state_tick > 0 && state_tick % 64 == 0).then(|| b.state_checksum());
                (state_tick, cs)
            }
            None => (0, None),
        };
        let mouse = MouseAimInput::new(mode as u8, x, y);
        let bytes = encode_client_input_with_mouse(tick, input_byte & 0x1F, client_checksum, mouse);
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_request_snapshot(&mut self) -> u32 {
        let from_tick = self.net.battle.as_ref().map_or(0, Battle::tick);
        let bytes = ClientMsg::RequestSnapshot { from_tick }.encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_encode_ping(&mut self, client_time_ms: u64) -> u32 {
        let bytes = ClientMsg::Ping { client_time_ms }.encode();
        self.write_out_bytes(&bytes)
    }

    pub fn net_on_server_msg(&mut self, raw: &[u8]) -> u32 {
        let (msg, tick_mouse_aims) = match decode_server_msg_with_mouse(raw) {
            Ok(m) => m,
            Err(err) => {
                self.net.last_code = 400;
                self.net.last_message = err.to_string();
                self.write_net_json("error");
                return self.commit_json_buf();
            }
        };

        let event_type = match msg {
            ServerMsg::Welcome {
                client_id,
                reconnect_token,
                your_slot,
                is_host,
                room_id,
                config,
                seats,
            } => {
                self.net.client_id = client_id;
                self.net.reconnect_token = reconnect_token;
                self.net.your_slot = your_slot;
                self.net.is_host = is_host;
                self.net.room_id = room_id;
                self.net.config = config;
                self.net.match_max_bullets =
                    self.net.config.to_battle_options().battle.max_bullets.min(10);
                self.net.update_seats(seats);
                self.net.last_code = 0;
                self.net.last_message.clear();
                "welcome"
            }
            ServerMsg::LobbyUpdate {
                host_slot,
                config,
                seats,
            } => {
                self.net.config = config;
                self.net.match_max_bullets =
                    self.net.config.to_battle_options().battle.max_bullets.min(10);
                self.net.is_host = self.net.your_slot.is_some() && self.net.your_slot == host_slot;
                self.net.update_seats(seats);
                self.net.last_code = 0;
                self.net.last_message.clear();
                "lobby"
            }
            ServerMsg::MatchStart(info) => {
                match Battle::new_configured_round(
                    usize::from(info.tank_count),
                    info.options,
                    info.fixed_maze,
                    info.seed,
                    info.spread_spawns,
                    info.team_2v2,
                ) {
                    Ok(battle) => {
                        self.net.config.brawl_mode = info.brawl_mode;
                        self.net.your_slot = info.your_slot;
                        let count = usize::from(info.tank_count);
                        let mut names = info.seat_names;
                        for idx in names.len()..count {
                            names.push(format!("P{}", idx + 1));
                        }
                        names.truncate(count);
                        self.net.match_names = names;
                        self.net.match_max_bullets = info.options.battle.max_bullets.min(10);
                        self.net.desync = false;
                        self.net.server_tick = battle.tick();
                        self.net.next_event_seq = self.net.next_event_seq.wrapping_add(1).max(1);
                        let tracker = FrameTracker::new(&battle, self.net.next_event_seq);
                        self.net.battle = Some(battle);
                        self.net.tracker = Some(tracker);
                        self.net.last_code = 0;
                        self.net.last_message.clear();
                        "match_start"
                    }
                    Err(err) => {
                        self.net.last_code = 500;
                        self.net.last_message = err.to_string();
                        "error"
                    }
                }
            }
            ServerMsg::TickBroadcast(frame) => {
                if let (Some(battle), Some(tracker)) =
                    (self.net.battle.as_mut(), self.net.tracker.as_mut())
                {
                    let expected = battle.tick() + 1;
                    if frame.tick == expected {
                        let count = battle.tanks().len();
                        self.inputs_scratch.clear();
                        for idx in 0..count {
                            let byte = frame.inputs.get(idx).copied().unwrap_or(0);
                            self.inputs_scratch.push(decode_input_byte(byte));
                            match tick_mouse_aims.get(idx).copied().flatten() {
                                Some(m) => {
                                    apply_mouse_aim_to_battle(
                                        battle,
                                        idx,
                                        m.mode,
                                        f64::from(m.x),
                                        f64::from(m.y),
                                    );
                                }
                                None => {
                                    apply_mouse_aim_to_battle(battle, idx, 0, 0.0, 0.0);
                                }
                            }
                        }
                        match battle.step_into(&self.inputs_scratch, &mut self.hits_scratch) {
                            Ok(_) => {
                                self.net.server_tick = frame.tick;
                                if let Some(server_cs) = frame.server_checksum {
                                    if server_cs != battle.state_checksum() {
                                        self.net.desync = true;
                                    }
                                }
                                tracker.advance(battle, &self.inputs_scratch);
                                self.net.next_event_seq = tracker.event_seq;
                            }
                            Err(err) => {
                                self.net.desync = true;
                                self.net.last_code = 500;
                                self.net.last_message = err.to_string();
                            }
                        }
                    } else if frame.tick > expected {
                        self.net.desync = true;
                    }
                } else {
                    self.net.desync = true;
                }
                "tick"
            }
            ServerMsg::StateSnapshot { tick, state_bytes } => {
                match Battle::from_state_bytes(&state_bytes) {
                    Ok(battle) => {
                        self.net.desync = false;
                        self.net.server_tick = tick;
                        self.net.next_event_seq = self.net.next_event_seq.wrapping_add(1).max(1);
                        let tracker = FrameTracker::new(&battle, self.net.next_event_seq);
                        if self.net.match_names.len() != battle.tanks().len() {
                            self.net.match_names = (0..battle.tanks().len())
                                .map(|i| format!("P{}", i + 1))
                                .collect();
                        }
                        self.net.battle = Some(battle);
                        self.net.tracker = Some(tracker);
                        self.net.last_code = 0;
                        self.net.last_message.clear();
                        "snapshot"
                    }
                    Err(err) => {
                        self.net.last_code = 422;
                        self.net.last_message = err;
                        "error"
                    }
                }
            }
            ServerMsg::Pong {
                client_time_ms,
                server_tick,
            } => {
                self.net.last_client_time_ms = client_time_ms;
                self.net.server_tick = server_tick;
                "pong"
            }
            ServerMsg::Error { code, message } => {
                self.net.last_code = code;
                self.net.last_message = message;
                "error"
            }
        };

        self.write_net_json(event_type);
        self.commit_json_buf()
    }

    pub fn net_lobby_json(&mut self) -> u32 {
        self.write_net_json("lobby");
        self.commit_json_buf()
    }

    fn write_net_json(&mut self, event_type: &str) {
        write_net_event_json(
            &mut self.json_buf,
            &NetEventView {
                event_type,
                desync: self.net.desync,
                reconnect_token: self.net.reconnect_token,
                your_slot: self.net.your_slot,
                is_host: self.net.is_host,
                room_id: &self.net.room_id,
                server_tick: self.net.server_tick,
                client_time_ms: self.net.last_client_time_ms,
                code: self.net.last_code,
                message: &self.net.last_message,
                config: self.net.config,
                seats: &self.net.seats,
            },
        );
    }

    // ---- Mode 2: Replay & Endgame Takeover ----

    pub fn replay_load(&mut self, bytes: &[u8]) -> u32 {
        let Ok(replay) = TtrepReplay::decode(bytes) else {
            return 0;
        };
        let Ok(mut scan_battle) = replay.build_battle() else {
            return 0;
        };

        let mut keyframes = Vec::with_capacity((replay.total_ticks / REPLAY_KEYFRAME_INTERVAL) as usize + 1);
        keyframes.push((0u32, scan_battle.to_state_bytes()));

        let mut kill_ticks = Vec::new();
        for t in 0..replay.total_ticks {
            if !replay.step_replay_tick(
                &mut scan_battle,
                t,
                &mut self.inputs_scratch,
                &mut self.hits_scratch,
            ) {
                return 0;
            }
            let next_t = t + 1;
            if !self.hits_scratch.is_empty() {
                kill_ticks.push(next_t);
            }
            if next_t % REPLAY_KEYFRAME_INTERVAL == 0 {
                keyframes.push((next_t, scan_battle.to_state_bytes()));
            }
        }

        let Ok(battle) = Battle::from_state_bytes(&keyframes[0].1) else {
            return 0;
        };

        self.replay.next_event_seq = self.replay.next_event_seq.wrapping_add(1).max(1);
        let tracker = FrameTracker::new(&battle, self.replay.next_event_seq);
        self.replay.replay = Some(replay);
        self.replay.battle = Some(battle);
        self.replay.tracker = Some(tracker);
        self.replay.keyframes = keyframes;
        self.replay.kill_ticks = kill_ticks;
        self.replay.current_tick = 0;
        self.replay.takeover = false;
        self.replay.takeover_slot = None;
        self.replay.takeover_origin_tick = 0;
        self.replay.takeover_bots.clear();
        1
    }

    pub fn replay_info_json(&mut self) -> u32 {
        let (loaded, seed, tank_count, total_ticks, names, scores): (
            bool,
            u64,
            u8,
            u32,
            &[String],
            &[u64],
        ) = match (&self.replay.replay, &self.replay.battle) {
            (Some(rep), Some(battle)) => (
                true,
                rep.seed,
                rep.tank_count,
                rep.total_ticks,
                &rep.names,
                battle.scores(),
            ),
            _ => (false, 0, 0, 0, &[], &[]),
        };
        write_replay_info_json(
            &mut self.json_buf,
            &ReplayInfoView {
                loaded,
                seed,
                tank_count,
                total_ticks,
                current_tick: self.replay.current_tick,
                takeover: self.replay.takeover,
                takeover_slot: self.replay.takeover_slot,
                takeover_origin_tick: self.replay.takeover_origin_tick,
                names,
                kill_ticks: &self.replay.kill_ticks,
                scores,
            },
        );
        self.commit_json_buf()
    }

    pub fn replay_seek(&mut self, target_tick: u32) -> u32 {
        let Some(replay) = self.replay.replay.as_ref() else {
            return 0;
        };
        let target = target_tick.min(replay.total_ticks);
        let Some(&(kf_tick, ref kf_bytes)) = self
            .replay
            .keyframes
            .iter()
            .rev()
            .find(|&&(t, _)| t <= target)
        else {
            return 0;
        };
        let Ok(mut battle) = Battle::from_state_bytes(kf_bytes) else {
            return 0;
        };
        for t in kf_tick..target {
            if !replay.step_replay_tick(
                &mut battle,
                t,
                &mut self.inputs_scratch,
                &mut self.hits_scratch,
            ) {
                return 0;
            }
        }

        self.replay.next_event_seq = self.replay.next_event_seq.wrapping_add(1).max(1);
        let tracker = FrameTracker::new(&battle, self.replay.next_event_seq);
        self.replay.battle = Some(battle);
        self.replay.tracker = Some(tracker);
        self.replay.current_tick = target;
        self.replay.takeover = false;
        self.replay.takeover_slot = None;
        self.replay.takeover_bots.clear();
        1
    }

    pub fn replay_step(&mut self, takeover_input: u8) -> u32 {
        let Some(replay) = self.replay.replay.as_ref() else {
            return 0;
        };
        let (Some(battle), Some(tracker)) =
            (self.replay.battle.as_mut(), self.replay.tracker.as_mut())
        else {
            return 0;
        };
        let count = usize::from(replay.tank_count);

        if self.replay.takeover {
            let Some(slot) = self.replay.takeover_slot else {
                return 0;
            };
            let visible = tracker.curr.visible_for(None);
            self.threats_scratch.update(battle.maze(), &visible);
            self.inputs_scratch.clear();
            for id in 0..count {
                let input = if id == slot {
                    decode_input_byte(takeover_input)
                } else if let Some(bot) = self
                    .replay
                    .takeover_bots
                    .get_mut(id)
                    .and_then(Option::as_mut)
                {
                    bot.input_with_world(battle.maze(), &visible, &self.threats_scratch)
                } else {
                    TankInput::default()
                };
                self.inputs_scratch.push(input);
            }
            if battle
                .step_into(&self.inputs_scratch, &mut self.hits_scratch)
                .is_err()
            {
                return 0;
            }
            tracker.advance(battle, &self.inputs_scratch);
            self.replay.next_event_seq = tracker.event_seq;
            1
        } else {
            if self.replay.current_tick >= replay.total_ticks {
                return 0;
            }
            if !replay.step_replay_tick(
                battle,
                self.replay.current_tick,
                &mut self.inputs_scratch,
                &mut self.hits_scratch,
            ) {
                return 0;
            }
            self.replay.current_tick += 1;
            tracker.advance(battle, &self.inputs_scratch);
            self.replay.next_event_seq = tracker.event_seq;
            1
        }
    }

    pub fn replay_set_mouse_aim(&mut self, mode: u32, x: f64, y: f64) -> u32 {
        if !self.replay.takeover {
            return 0;
        }
        let (Some(slot), Some(battle)) = (self.replay.takeover_slot, self.replay.battle.as_mut())
        else {
            return 0;
        };
        apply_mouse_aim_to_battle(battle, slot, mode as u8, x, y)
    }

    pub fn replay_takeover(&mut self, slot: u32) -> u32 {
        let Some(replay) = self.replay.replay.as_ref() else {
            return 0;
        };
        let count = usize::from(replay.tank_count);
        let slot_idx = slot as usize;
        if slot_idx >= count || self.replay.battle.is_none() {
            return 0;
        }
        if !self.replay.takeover {
            self.replay.takeover_origin_tick = self.replay.current_tick;
        }
        self.replay.takeover = true;
        self.replay.takeover_slot = Some(slot_idx);
        let settings = replay.battle_options().battle;
        self.replay.takeover_bots = (0..count)
            .map(|id| (id != slot_idx).then(|| LaikaBot::new(id, settings)))
            .collect();
        if let Some(tracker) = self.replay.tracker.as_mut() {
            tracker.sounds.clear();
            tracker.explosions.clear();
            tracker.events.clear();
            tracker.event_seq = tracker.event_seq.wrapping_add(1).max(1);
            self.replay.next_event_seq = tracker.event_seq;
        }
        1
    }

    pub fn replay_cancel_takeover(&mut self) -> u32 {
        if self.replay.replay.is_none() {
            return 0;
        }
        let origin = self.replay.takeover_origin_tick;
        self.replay_seek(origin)
    }

    // ---- Unified Render Snapshot JSON ----

    pub fn render_snapshot_json(&mut self, mode: u32) -> u32 {
        match mode {
            0 => {
                if let Some(local) = &self.local {
                    let your_slot = (0..local.battle.tanks().len())
                        .find(|&id| (local.ai_mask & (1u32 << id)) == 0);
                    let laika_action = active_laika_action(&local.bots, &local.battle);
                    write_render_snapshot_json(
                        &mut self.json_buf,
                        &local.battle,
                        &local.tracker,
                        &local.tracker.events,
                        your_slot,
                        &local.names,
                        local.ai_mask,
                        local.settings.max_bullets.min(10),
                        local.brawl_mode,
                        laika_action,
                    );
                } else {
                    write_invalid_snapshot_json(&mut self.json_buf);
                }
            }
            1 => {
                if let (Some(battle), Some(tracker)) = (&self.net.battle, &self.net.tracker) {
                    write_render_snapshot_json(
                        &mut self.json_buf,
                        battle,
                        tracker,
                        &tracker.events,
                        self.net.your_slot.map(usize::from),
                        &self.net.match_names,
                        self.net.ai_mask,
                        self.net.match_max_bullets,
                        self.net.config.brawl_mode,
                        "",
                    );
                } else {
                    write_invalid_snapshot_json(&mut self.json_buf);
                }
            }
            2 => {
                if let (Some(replay), Some(battle), Some(tracker)) =
                    (&self.replay.replay, &self.replay.battle, &self.replay.tracker)
                {
                    let count = usize::from(replay.tank_count);
                    let ai_mask = if self.replay.takeover {
                        let all = (1u32 << count) - 1;
                        match self.replay.takeover_slot {
                            Some(s) if s < count => all & !(1u32 << s),
                            _ => all,
                        }
                    } else {
                        0
                    };
                    let laika_action = if self.replay.takeover {
                        active_laika_action(&self.replay.takeover_bots, battle)
                    } else {
                        ""
                    };
                    write_render_snapshot_json(
                        &mut self.json_buf,
                        battle,
                        tracker,
                        &tracker.events,
                        self.replay.takeover_slot,
                        &replay.names,
                        ai_mask,
                        replay.battle_options().battle.max_bullets.min(10),
                        false,
                        laika_action,
                    );
                } else {
                    write_invalid_snapshot_json(&mut self.json_buf);
                }
            }
            _ => write_invalid_snapshot_json(&mut self.json_buf),
        }
        self.commit_json_buf()
    }
}

struct LocalSession {
    battle: Battle,
    settings: BattleSettings,
    seed: u64,
    fixed_maze: Option<MazeOptions>,
    ai_mask: u32,
    bots: Vec<Option<LaikaBot>>,
    names: Vec<String>,
    tracker: FrameTracker,
    brawl_mode: bool,
    next_brawl_crate_tick: Option<u64>,
    recorder: RoundRecorder,
}

impl LocalSession {
    fn apply_brawl_loadout(&mut self) {
        // 第一波严格等待原版 4399 计时器触发公平等距刷箱，之后间隔 50 tick 再刷额外箱。
        self.next_brawl_crate_tick = None;
    }
}

struct NetSession {
    client_id: u32,
    reconnect_token: u64,
    your_slot: Option<u8>,
    is_host: bool,
    room_id: String,
    config: RoomConfig,
    seats: Vec<LobbySeat>,
    match_names: Vec<String>,
    match_max_bullets: usize,
    ai_mask: u32,
    server_tick: u64,
    last_client_time_ms: u64,
    last_code: u16,
    last_message: String,
    desync: bool,
    battle: Option<Battle>,
    tracker: Option<FrameTracker>,
    next_event_seq: u64,
}

impl NetSession {
    fn new() -> Self {
        Self {
            client_id: 0,
            reconnect_token: 0,
            your_slot: None,
            is_host: false,
            room_id: String::new(),
            config: RoomConfig::default(),
            seats: Vec::new(),
            match_names: Vec::new(),
            match_max_bullets: RoomConfig::default()
                .to_battle_options()
                .battle
                .max_bullets
                .min(10),
            ai_mask: 0,
            server_tick: 0,
            last_client_time_ms: 0,
            last_code: 0,
            last_message: String::new(),
            desync: false,
            battle: None,
            tracker: None,
            next_event_seq: 0,
        }
    }

    fn update_seats(&mut self, seats: Vec<LobbySeat>) {
        let mut mask = 0u32;
        for seat in &seats {
            if seat.occupied
                && seat.slot < 8
                && matches!(seat.role, SeatRole::ServerLaika | SeatRole::BotBridge)
            {
                mask |= 1u32 << seat.slot;
            }
        }
        self.ai_mask = mask;
        self.seats = seats;
    }
}

struct ReplaySession {
    replay: Option<TtrepReplay>,
    battle: Option<Battle>,
    tracker: Option<FrameTracker>,
    keyframes: Vec<(u32, Vec<u8>)>,
    kill_ticks: Vec<u32>,
    current_tick: u32,
    takeover: bool,
    takeover_slot: Option<usize>,
    takeover_origin_tick: u32,
    takeover_bots: Vec<Option<LaikaBot>>,
    next_event_seq: u64,
}

impl ReplaySession {
    fn new() -> Self {
        Self {
            replay: None,
            battle: None,
            tracker: None,
            keyframes: Vec::new(),
            kill_ticks: Vec::new(),
            current_tick: 0,
            takeover: false,
            takeover_slot: None,
            takeover_origin_tick: 0,
            takeover_bots: Vec::new(),
            next_event_seq: 0,
        }
    }
}

fn laika_status_str(status: LaikaStatus) -> &'static str {
    match status {
        LaikaStatus::Idle => "Idle",
        LaikaStatus::Pursuing => "Pursuing",
        LaikaStatus::Collecting => "Collecting",
        LaikaStatus::Retreating => "Retreating",
        LaikaStatus::Dodging => "Dodging",
        LaikaStatus::Recovering => "Recovering",
        LaikaStatus::Aiming => "Aiming",
        LaikaStatus::Firing => "Firing",
    }
}

fn active_laika_action(bots: &[Option<LaikaBot>], battle: &Battle) -> &'static str {
    let tanks = battle.tanks();
    let bot = bots
        .iter()
        .enumerate()
        .find_map(|(id, slot)| {
            let b = slot.as_ref()?;
            tanks.get(id).is_some_and(|t| t.is_alive()).then_some(b)
        })
        .or_else(|| bots.iter().find_map(Option::as_ref));
    bot.map_or("", |b| laika_status_str(b.status()))
}

fn map_weapon_id(id: u32) -> Option<WeaponKind> {
    match id {
        0 => Some(WeaponKind::Bullet),
        1 => Some(WeaponKind::Laser),
        2 => Some(WeaponKind::Frag),
        3 => Some(WeaponKind::Gatling),
        4 => Some(WeaponKind::Homing),
        5 => Some(WeaponKind::RcMissile),
        6 => Some(WeaponKind::DeathRay),
        7 => Some(WeaponKind::Mine),
        _ => None,
    }
}

fn apply_mouse_aim_to_battle(battle: &mut Battle, slot: usize, mode: u8, x: f64, y: f64) -> u32 {
    if slot >= battle.tanks().len() {
        return 0;
    }
    let valid_pt = x.is_finite() && y.is_finite();
    match mode {
        1 if valid_pt => {
            let p = Point::new(x, y);
            battle.set_mouse_aim(slot, Some(p));
            battle.set_remote_aim(slot, Some(p));
            1
        }
        2 if valid_pt => {
            let p = Point::new(x, y);
            battle.set_mouse_aim(slot, None);
            battle.set_remote_aim(slot, Some(p));
            1
        }
        _ => {
            battle.set_mouse_aim(slot, None);
            battle.set_remote_aim(slot, None);
            1
        }
    }
}
