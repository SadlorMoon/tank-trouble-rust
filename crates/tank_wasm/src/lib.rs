//! Zero-CLI-dependency WebAssembly engine for TankTrouble Rust.
//!
//! Exports a flat `extern "C"` linear-memory ABI requiring no `wasm-pack` or `wasm-bindgen-cli`:
//! - Mode 0 (`local_*`): Instant local play vs `LaikaBot` AI (FFA or Team 2-way split).
//! - Mode 1 (`replay_*`): Deterministic `.ttrep` replay playback with sparse 100-tick checkpoints.
//! - Mode 2 (`net_*`): `tank_net` binary protocol encoder/decoder + authoritative mirror for WebSocket play.
//! - `render_snapshot_json(mode)`: Compact viewer-filtered JSON snapshot for HTML5 Canvas2D rendering.

pub mod json;
pub mod local;
pub mod net;
pub mod replay;

pub use tank_core;
pub use tank_net;

use std::slice;
use std::sync::{Mutex, OnceLock};

use crate::json::JsonWriter;
use crate::local::LocalSession;
use crate::net::NetSession;
use crate::replay::ReplaySession;

/// Internal engine holding all three web modes and the shared linear-memory output buffer.
pub struct WasmEngine {
    out_buf: Vec<u8>,
    last_error: String,
    local: Option<LocalSession>,
    replay: Option<ReplaySession>,
    net: NetSession,
}

impl Default for WasmEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl WasmEngine {
    pub fn new() -> Self {
        Self {
            out_buf: Vec::with_capacity(16 * 1024),
            last_error: String::new(),
            local: None,
            replay: None,
            net: NetSession::new(),
        }
    }

    fn set_out(&mut self, data: Vec<u8>) -> usize {
        self.out_buf = data;
        self.out_buf.len()
    }

    fn set_err(&mut self, msg: String) {
        self.last_error = msg;
    }

    pub fn out_bytes(&self) -> &[u8] {
        &self.out_buf
    }

    pub fn last_error_str(&self) -> &str {
        &self.last_error
    }

    pub fn local_new(
        &mut self,
        seed: u64,
        tank_count: u32,
        arena_balanced: bool,
        team_mode: bool,
    ) -> u32 {
        self.local_new_ex(seed, tank_count, arena_balanced, team_mode, 1, 0, false, 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn local_new_ex(
        &mut self,
        seed: u64,
        tank_count: u32,
        arena_balanced: bool,
        team_mode: bool,
        lives: u32,
        symmetry: u32,
        airdrop: bool,
        storm_start: u32,
    ) -> u32 {
        match LocalSession::new_ex(
            seed,
            tank_count,
            arena_balanced,
            team_mode,
            lives,
            symmetry,
            airdrop,
            storm_start,
        ) {
            Ok(session) => {
                self.last_error.clear();
                self.local = Some(session);
                1
            }
            Err(e) => {
                self.set_err(e);
                0
            }
        }
    }

    pub fn local_step(&mut self, input_byte: u8) -> u32 {
        let Some(local) = self.local.as_mut() else {
            self.set_err("local session not initialized".to_string());
            return 0;
        };
        match local.step(input_byte) {
            Ok(tick) => tick as u32,
            Err(e) => {
                self.set_err(e);
                0
            }
        }
    }

    pub fn local_restart_round(&mut self) -> u32 {
        let Some(local) = self.local.as_mut() else {
            self.set_err("local session not initialized".to_string());
            return 0;
        };
        match local.restart_round() {
            Ok(round) => round as u32,
            Err(e) => {
                self.set_err(e);
                0
            }
        }
    }

    pub fn local_set_weapon(&mut self, slot: usize, weapon_id: u32) -> u32 {
        let Some(local) = self.local.as_mut() else {
            self.set_err("local session not initialized".to_string());
            return 0;
        };
        u32::from(local.set_weapon(slot, weapon_id))
    }

    pub fn local_set_equipment(&mut self, slot: usize, equip_id: u32) -> u32 {
        let Some(local) = self.local.as_mut() else {
            self.set_err("local session not initialized".to_string());
            return 0;
        };
        u32::from(local.set_equipment(slot, equip_id))
    }

    pub fn replay_takeover(&mut self, human_slot: usize) -> u32 {
        let Some(replay) = self.replay.as_ref() else {
            self.set_err("replay session not loaded".to_string());
            return 0;
        };
        let (battle, names, ping_board) = match replay.clone_takeover_state(human_slot) {
            Ok(data) => data,
            Err(e) => {
                self.set_err(e);
                return 0;
            }
        };
        match LocalSession::from_takeover(battle, human_slot, names, ping_board) {
            Ok(session) => {
                self.last_error.clear();
                self.local = Some(session);
                1
            }
            Err(e) => {
                self.set_err(e);
                0
            }
        }
    }

    pub fn replay_load(&mut self, text: &str) -> u32 {
        match ReplaySession::load_from_str(text) {
            Ok(session) => {
                let total = session.total_ticks() as u32;
                self.last_error.clear();
                self.replay = Some(session);
                total
            }
            Err(e) => {
                self.set_err(e);
                0
            }
        }
    }

    pub fn replay_seek(&mut self, target_tick: u32) -> u32 {
        let Some(replay) = self.replay.as_mut() else {
            self.set_err("replay session not loaded".to_string());
            return 0;
        };
        match replay.seek(target_tick as usize) {
            Ok(cur) => cur as u32,
            Err(e) => {
                self.set_err(e);
                0
            }
        }
    }

    pub fn replay_step(&mut self) -> u32 {
        let Some(replay) = self.replay.as_mut() else {
            self.set_err("replay session not loaded".to_string());
            return 0;
        };
        match replay.step() {
            Ok(cur) => cur as u32,
            Err(e) => {
                self.set_err(e);
                0
            }
        }
    }

    pub fn replay_info_json(&mut self) -> usize {
        let Some(replay) = self.replay.as_ref() else {
            self.set_err("replay session not loaded".to_string());
            return self.set_out(b"null".to_vec());
        };
        let bytes = replay.info_json();
        self.set_out(bytes)
    }

    pub fn net_reset(&mut self) {
        self.net.reset();
        self.last_error.clear();
    }

    pub fn net_encode_join(
        &mut self,
        room_id: &str,
        player_name: &str,
        role: u32,
        team: u32,
    ) -> usize {
        let bytes = NetSession::encode_join(room_id, player_name, role, team);
        self.set_out(bytes)
    }

    pub fn net_encode_configure_seat(&mut self, team: u32, ready: bool) -> usize {
        let bytes = NetSession::encode_configure_seat(team, ready);
        self.set_out(bytes)
    }

    pub fn net_encode_host_add_laika(&mut self, team: u32) -> usize {
        let bytes = NetSession::encode_host_add_laika(team);
        self.set_out(bytes)
    }

    pub fn net_encode_host_remove_laika(&mut self) -> usize {
        let bytes = NetSession::encode_host_remove_laika();
        self.set_out(bytes)
    }

    pub fn net_encode_host_start(&mut self, seed: u64, has_seed: bool) -> usize {
        let bytes = NetSession::encode_host_start(seed, has_seed);
        self.set_out(bytes)
    }

    pub fn net_encode_host_restart(&mut self) -> usize {
        let bytes = NetSession::encode_host_restart();
        self.set_out(bytes)
    }

    pub fn net_encode_input(
        &mut self,
        tick: u64,
        input_byte: u8,
        include_checksum: bool,
    ) -> usize {
        let bytes = self.net.encode_input(tick, input_byte, include_checksum);
        self.set_out(bytes)
    }

    pub fn net_encode_request_snapshot(&mut self, from_tick: u64) -> usize {
        let bytes = NetSession::encode_request_snapshot(from_tick);
        self.set_out(bytes)
    }

    pub fn net_encode_ping(&mut self, client_time_ms: u64) -> usize {
        let bytes = NetSession::encode_ping(client_time_ms);
        self.set_out(bytes)
    }

    pub fn net_on_server_msg(&mut self, bytes: &[u8]) -> usize {
        match self.net.on_server_msg(bytes) {
            Ok(json) => self.set_out(json),
            Err(e) => {
                self.set_err(e.clone());
                let mut w = JsonWriter::with_capacity(128);
                w.raw("{\"type\":\"error\",\"code\":0,\"message\":");
                w.str(&e);
                w.ch('}');
                self.set_out(w.into_bytes())
            }
        }
    }

    pub fn render_snapshot_json(&mut self, mode: u32) -> usize {
        let bytes = match mode {
            0 => self.local.as_mut().map(LocalSession::render_snapshot_json),
            1 => self.replay.as_mut().map(ReplaySession::render_snapshot_json),
            2 => self.net.render_snapshot_json(),
            _ => None,
        };
        match bytes {
            Some(data) => self.set_out(data),
            None => self.set_out(b"null".to_vec()),
        }
    }

    pub fn copy_last_error_to_out(&mut self) -> usize {
        let bytes = self.last_error.as_bytes().to_vec();
        self.set_out(bytes)
    }
}

static ENGINE: OnceLock<Mutex<WasmEngine>> = OnceLock::new();

fn with_engine<R>(f: impl FnOnce(&mut WasmEngine) -> R) -> R {
    let mutex = ENGINE.get_or_init(|| Mutex::new(WasmEngine::new()));
    let mut guard = mutex.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

unsafe fn read_bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

// ============================================================================
// Linear Memory & Output Buffer Helpers
// ============================================================================

#[no_mangle]
pub extern "C" fn wasm_alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

#[no_mangle]
pub unsafe extern "C" fn wasm_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        let cap = len.max(1);
        drop(Vec::from_raw_parts(ptr, 0, cap));
    }
}

#[no_mangle]
pub extern "C" fn wasm_out_ptr() -> *const u8 {
    with_engine(|eng| eng.out_buf.as_ptr())
}

#[no_mangle]
pub extern "C" fn wasm_out_len() -> usize {
    with_engine(|eng| eng.out_buf.len())
}

#[no_mangle]
pub extern "C" fn last_error() -> usize {
    with_engine(WasmEngine::copy_last_error_to_out)
}

// ============================================================================
// Mode 1: Local Instant Play vs Laika
// ============================================================================

#[no_mangle]
pub extern "C" fn local_new(
    seed: u64,
    tank_count: u32,
    arena_balanced: u32,
    team_mode: u32,
) -> u32 {
    with_engine(|eng| eng.local_new(seed, tank_count, arena_balanced != 0, team_mode != 0))
}

#[no_mangle]
pub extern "C" fn local_new_ex(
    seed: u64,
    tank_count: u32,
    arena_balanced: u32,
    team_mode: u32,
    lives: u32,
    symmetry: u32,
    airdrop: u32,
    storm_start: u32,
) -> u32 {
    with_engine(|eng| {
        eng.local_new_ex(
            seed,
            tank_count,
            arena_balanced != 0,
            team_mode != 0,
            lives,
            symmetry,
            airdrop != 0,
            storm_start,
        )
    })
}

#[no_mangle]
pub extern "C" fn local_step(input_byte: u32) -> u32 {
    with_engine(|eng| eng.local_step((input_byte & 0x1F) as u8))
}

#[no_mangle]
pub extern "C" fn local_restart_round() -> u32 {
    with_engine(WasmEngine::local_restart_round)
}

#[no_mangle]
pub extern "C" fn local_set_weapon(slot: u32, weapon_id: u32) -> u32 {
    with_engine(|eng| eng.local_set_weapon(slot as usize, weapon_id))
}

#[no_mangle]
pub extern "C" fn local_set_equipment(slot: u32, equip_id: u32) -> u32 {
    with_engine(|eng| eng.local_set_equipment(slot as usize, equip_id))
}

// ============================================================================
// Mode 2: Browser `.ttrep` Replay Player
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn replay_load(ptr: *const u8, len: usize) -> u32 {
    let raw = read_bytes(ptr, len);
    match std::str::from_utf8(raw) {
        Ok(text) => with_engine(|eng| eng.replay_load(text)),
        Err(_) => {
            with_engine(|eng| eng.set_err("replay payload is not valid UTF-8".to_string()));
            0
        }
    }
}

#[no_mangle]
pub extern "C" fn replay_seek(target_tick: u32) -> u32 {
    with_engine(|eng| eng.replay_seek(target_tick))
}

#[no_mangle]
pub extern "C" fn replay_step() -> u32 {
    with_engine(WasmEngine::replay_step)
}

#[no_mangle]
pub extern "C" fn replay_info_json() -> usize {
    with_engine(WasmEngine::replay_info_json)
}

#[no_mangle]
pub extern "C" fn replay_takeover(human_slot: u32) -> u32 {
    with_engine(|eng| eng.replay_takeover(human_slot as usize))
}

// ============================================================================
// Mode 3: WebSocket Online Multiplayer (`tank_net` Binary Protocol Bridge)
// ============================================================================

#[no_mangle]
pub extern "C" fn net_reset() {
    with_engine(WasmEngine::net_reset);
}

#[no_mangle]
pub unsafe extern "C" fn net_encode_join(
    room_ptr: *const u8,
    room_len: usize,
    name_ptr: *const u8,
    name_len: usize,
    role: u32,
    team: u32,
) -> usize {
    let room = std::str::from_utf8(read_bytes(room_ptr, room_len)).unwrap_or("lobby");
    let name = std::str::from_utf8(read_bytes(name_ptr, name_len)).unwrap_or("Player");
    with_engine(|eng| eng.net_encode_join(room, name, role, team))
}

#[no_mangle]
pub extern "C" fn net_encode_configure_seat(team: u32, ready: u32) -> usize {
    with_engine(|eng| eng.net_encode_configure_seat(team, ready != 0))
}

#[no_mangle]
pub extern "C" fn net_encode_host_add_laika(team: u32) -> usize {
    with_engine(|eng| eng.net_encode_host_add_laika(team))
}

#[no_mangle]
pub extern "C" fn net_encode_host_remove_laika() -> usize {
    with_engine(WasmEngine::net_encode_host_remove_laika)
}

#[no_mangle]
pub extern "C" fn net_encode_host_start(seed: u64, has_seed: u32) -> usize {
    with_engine(|eng| eng.net_encode_host_start(seed, has_seed != 0))
}

#[no_mangle]
pub extern "C" fn net_encode_host_restart() -> usize {
    with_engine(WasmEngine::net_encode_host_restart)
}

#[no_mangle]
pub extern "C" fn net_encode_input(tick: u64, input_byte: u32, include_checksum: u32) -> usize {
    with_engine(|eng| eng.net_encode_input(tick, (input_byte & 0x1F) as u8, include_checksum != 0))
}

#[no_mangle]
pub extern "C" fn net_encode_request_snapshot(from_tick: u64) -> usize {
    with_engine(|eng| eng.net_encode_request_snapshot(from_tick))
}

#[no_mangle]
pub extern "C" fn net_encode_ping(client_time_ms: u64) -> usize {
    with_engine(|eng| eng.net_encode_ping(client_time_ms))
}

#[no_mangle]
pub unsafe extern "C" fn net_on_server_msg(ptr: *const u8, len: usize) -> usize {
    let raw = read_bytes(ptr, len);
    with_engine(|eng| eng.net_on_server_msg(raw))
}

// ============================================================================
// Unified Render Snapshot Export
// ============================================================================

#[no_mangle]
pub extern "C" fn render_snapshot_json(mode: u32) -> usize {
    with_engine(|eng| eng.render_snapshot_json(mode))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;
    use tank_core::{
        Battle, BattleOptions, MazeOptions, Point, TankInput, TeamPingKind, WeaponKind,
    };
    use tank_net::{
        encode_input_byte, ClientMsg, HostAction, LobbySeat, MatchStartInfo, NetPing, RoomConfig,
        SeatRole, ServerMsg, TickFrame,
    };

    #[test]
    fn local_play_steps_with_laika_and_serializes_snapshot() {
        let mut eng = WasmEngine::new();
        assert_eq!(eng.local_new(2026, 4, true, true), 1);

        // Verify team split (2 vs 2) and weapon override
        assert_eq!(eng.local_set_weapon(0, 1), 1); // Laser
        for tick in 1..=30u32 {
            let input = if tick % 3 == 0 { 0x01 | 0x04 } else { 0x01 };
            assert_eq!(eng.local_step(input), tick);
        }

        let len = eng.render_snapshot_json(0);
        assert!(len > 100);
        let json = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(json.contains("\"tick\":30"));
        assert!(json.contains("\"round\":1"));
        assert!(json.contains("\"names\":[\"You\",\"Laika-1\",\"Laika-2\",\"Laika-3\"]"));
        assert!(json.contains("\"teams\":[1,1,2,2]"));
        assert!(json.contains("\"walls\":["));
        assert!(json.contains("\"tanks\":["));
        assert!(json.contains("\"checksum\":\""));

        assert_eq!(eng.local_restart_round(), 2);
    }

    #[test]
    fn replay_load_step_and_bit_exact_seek() {
        // Generate a real 240-tick deterministic battle and serialize it into `.ttrep` text
        let seed = 4242u64;
        let tank_count = 4usize;
        let maze = MazeOptions::for_arena(tank_count);
        let mut opts = BattleOptions::arena(tank_count);
        opts.teams[0] = Some(1);
        opts.teams[1] = Some(1);
        opts.teams[2] = Some(2);
        opts.teams[3] = Some(2);

        let mut reference =
            Battle::new_random_round_with_options(tank_count, opts, Some(maze), seed).unwrap();
        let mut hex = String::new();
        let mut checksums = Vec::new();
        checksums.push(reference.state_checksum());

        for t in 0..240usize {
            let mut inputs = [TankInput::default(); 4];
            for (slot, inp) in inputs.iter_mut().enumerate() {
                inp.forward = (t + slot) % 5 < 3;
                inp.left = (t + slot * 3) % 7 == 0;
                inp.right = (t + slot * 5) % 11 == 0;
                inp.fire = (t + slot * 2) % 13 == 0;
                let _ = write!(hex, "{:02x}", encode_input_byte(*inp));
            }
            reference.step(&inputs).unwrap();
            checksums.push(reference.state_checksum());
        }

        let ttrep = format!(
            "TTREP_V1\nseed={seed}\ntanks={tank_count}\nmaze={}x{}:{}\nbots=Alpha,Bravo,Charlie,Delta\nteams=1,1,2,2\npings=10:0:1:focus:2:120.50:80.25:10;15:1:1:mine_warning:-1:210.00:140.00:15\nhex={hex}\n",
            maze.width,
            maze.height,
            u8::from(maze.open_dead_ends),
        );

        let mut eng = WasmEngine::new();
        assert_eq!(eng.replay_load(&ttrep), 240);

        // Info JSON
        let info_len = eng.replay_info_json();
        assert!(info_len > 20);
        let info_json = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(info_json.contains("\"total_ticks\":240"));
        assert!(info_json.contains("\"names\":[\"Alpha\",\"Bravo\",\"Charlie\",\"Delta\"]"));
        assert!(info_json.contains("\"teams\":[1,1,2,2]"));

        // Step 15 ticks and verify ping + checksum match
        for expected in 1..=15u32 {
            assert_eq!(eng.replay_step(), expected);
        }
        assert_eq!(
            eng.replay.as_ref().unwrap().battle().state_checksum(),
            checksums[15]
        );
        eng.render_snapshot_json(1);
        let snap15 = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(snap15.contains("\"kind\":\"focus\""));

        // Seek forward past checkpoint 200 to tick 235
        assert_eq!(eng.replay_seek(235), 235);
        assert_eq!(
            eng.replay.as_ref().unwrap().battle().state_checksum(),
            checksums[235]
        );

        // Seek backward across checkpoints to tick 107
        assert_eq!(eng.replay_seek(107), 107);
        assert_eq!(
            eng.replay.as_ref().unwrap().battle().state_checksum(),
            checksums[107]
        );

        // Seek to 0
        assert_eq!(eng.replay_seek(0), 0);
        assert_eq!(
            eng.replay.as_ref().unwrap().battle().state_checksum(),
            checksums[0]
        );
    }

    #[test]
    fn net_protocol_round_trip_desync_detection_and_snapshot_recovery() {
        let mut eng = WasmEngine::new();

        // 1. Encode JoinRoom + Host actions + Ping and verify with tank_net::ClientMsg::decode
        eng.net_encode_join("room-alpha", "WebPlayer", 0, 1);
        assert_eq!(
            ClientMsg::decode(eng.out_bytes()).unwrap(),
            ClientMsg::JoinRoom {
                room_id: "room-alpha".to_string(),
                player_name: "WebPlayer".to_string(),
                role: SeatRole::Human,
                preferred_team: Some(1),
            }
        );

        eng.net_encode_host_add_laika(2);
        assert_eq!(
            ClientMsg::decode(eng.out_bytes()).unwrap(),
            ClientMsg::HostCommand(HostAction::AddLaika { team: Some(2) })
        );

        eng.net_encode_host_start(9999, true);
        assert_eq!(
            ClientMsg::decode(eng.out_bytes()).unwrap(),
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(9999) })
        );

        eng.net_encode_host_restart();
        assert_eq!(
            ClientMsg::decode(eng.out_bytes()).unwrap(),
            ClientMsg::HostCommand(HostAction::RestartRound)
        );

        eng.net_encode_ping(123456);
        assert_eq!(
            ClientMsg::decode(eng.out_bytes()).unwrap(),
            ClientMsg::Ping {
                client_time_ms: 123456
            }
        );

        // 2. Feed Welcome & LobbyUpdate
        let welcome = ServerMsg::Welcome {
            room_id: "room-alpha".into(),
            client_id: 7,
            your_slot: Some(0),
            is_host: true,
            config: RoomConfig::default(),
        }
        .encode();
        eng.net_on_server_msg(&welcome);
        let w_json = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(w_json.contains("\"type\":\"welcome\""));
        assert!(w_json.contains("\"is_host\":true"));

        let lobby = ServerMsg::LobbyUpdate {
            room_id: "room-alpha".into(),
            seats: vec![LobbySeat {
                slot: 0,
                occupied: true,
                role: SeatRole::Human,
                team: Some(1),
                ready: true,
                name: "WebPlayer".into(),
            }],
            in_match: false,
            config: RoomConfig::default(),
        }
        .encode();
        eng.net_on_server_msg(&lobby);
        assert!(std::str::from_utf8(eng.out_bytes())
            .unwrap()
            .contains("\"type\":\"lobby\""));

        // 3. Feed MatchStart and verify mirror battle matches authoritative server battle
        let seed = 7777u64;
        let maze = MazeOptions::for_arena(2);
        let options = BattleOptions::arena(2);
        let mut server_battle =
            Battle::new_random_round_with_options(2, options, Some(maze), seed).unwrap();

        let match_start = ServerMsg::MatchStart(MatchStartInfo {
            seed,
            tank_count: 2,
            maze,
            options,
            bot_names: vec!["WebPlayer".into(), "Laika-1".into()],
            your_slot: Some(0),
        })
        .encode();
        eng.net_on_server_msg(&match_start);
        assert!(std::str::from_utf8(eng.out_bytes())
            .unwrap()
            .contains("\"type\":\"match_started\""));

        // Encode client input with checksum attached
        eng.net_encode_input(0, 0x11, true);
        let decoded_in = ClientMsg::decode(eng.out_bytes()).unwrap();
        match decoded_in {
            ClientMsg::InputTick {
                tick,
                input_byte,
                client_checksum,
                ..
            } => {
                assert_eq!(tick, 0);
                assert_eq!(input_byte, 0x11);
                assert_eq!(client_checksum, Some(server_battle.state_checksum()));
            }
            other => panic!("unexpected msg: {other:?}"),
        }

        // 4. Advance authoritative battle 2 ticks; send TickBroadcast 1 (matching checksum)
        let f1_inputs = [
            tank_net::decode_input_byte(0x01),
            tank_net::decode_input_byte(0x04),
        ];
        server_battle.step(&f1_inputs).unwrap();
        let tb1 = ServerMsg::TickBroadcast(TickFrame {
            tick: 1,
            inputs: vec![0x01, 0x04],
            pings: vec![NetPing {
                sender: 0,
                team: 1,
                tick: 0,
                kind: TeamPingKind::HoldLine,
                position: Point::new(50.0, 60.0),
            }],
            server_checksum: Some(server_battle.state_checksum()),
        })
        .encode();
        eng.net_on_server_msg(&tb1);
        let tb1_json = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(tb1_json.contains("\"type\":\"tick\""));
        assert!(tb1_json.contains("\"desync\":false"));
        assert!(tb1_json.contains("\"need_snapshot\":false"));

        // 5. Send TickBroadcast 2 with intentionally wrong checksum -> desync + need_snapshot
        let f2_inputs = [
            tank_net::decode_input_byte(0x11),
            tank_net::decode_input_byte(0x02),
        ];
        server_battle.step(&f2_inputs).unwrap();
        let tb2_bad = ServerMsg::TickBroadcast(TickFrame {
            tick: 2,
            inputs: vec![0x11, 0x02],
            pings: Vec::new(),
            server_checksum: Some(server_battle.state_checksum() ^ 0xDEAD),
        })
        .encode();
        eng.net_on_server_msg(&tb2_bad);
        let tb2_json = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(tb2_json.contains("\"desync\":true"));
        assert!(tb2_json.contains("\"need_snapshot\":true"));

        // 6. RequestSnapshot encode + StateSnapshot restore
        eng.net_encode_request_snapshot(2);
        assert_eq!(
            ClientMsg::decode(eng.out_bytes()).unwrap(),
            ClientMsg::RequestSnapshot { from_tick: 2 }
        );

        let snap_msg = ServerMsg::StateSnapshot {
            tick: server_battle.tick(),
            round: server_battle.round_number(),
            state_bytes: server_battle.to_state_bytes(),
            active_pings: Vec::new(),
        }
        .encode();
        eng.net_on_server_msg(&snap_msg);
        let snap_evt = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(snap_evt.contains("\"type\":\"snapshot\""));
        assert_eq!(
            eng.net.battle().unwrap().state_checksum(),
            server_battle.state_checksum()
        );

        // Render snapshot for online mode
        assert!(eng.render_snapshot_json(2) > 100);
        let render_json = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(render_json.contains("\"viewer\":0"));
        assert!(render_json.contains(&format!("{:016x}", server_battle.state_checksum())));
    }

    #[test]
    fn extern_c_abi_smoke_test() {
        unsafe {
            assert_eq!(local_new(1337, 2, 1, 0), 1);
            assert_eq!(local_step(0x01), 1);
            let len = render_snapshot_json(0);
            assert!(len > 100);
            assert_eq!(wasm_out_len(), len);
            let bytes = slice::from_raw_parts(wasm_out_ptr(), len);
            let s = std::str::from_utf8(bytes).unwrap();
            assert!(s.contains("\"tick\":1"));

            // Test alloc/free round-trip
            let buf = wasm_alloc(16);
            assert!(!buf.is_null());
            slice::from_raw_parts_mut(buf, 4).copy_from_slice(b"test");
            wasm_free(buf, 16);

            // Verify invalid weapon returns 0
            assert_eq!(local_set_weapon(0, 99), 0);
            assert_eq!(local_set_weapon(0, WeaponKind::Mine as u32), 1);

            // Verify equipment ABI
            assert_eq!(local_set_equipment(0, 99), 0);
            assert_eq!(local_set_equipment(0, 3), 1); // ElectroShield
            assert_eq!(local_set_equipment(0, 2), 1); // Shield
            assert_eq!(local_set_equipment(0, 1), 1); // ElToro (auto-resets weapon to Bullet)
            assert_eq!(local_set_equipment(0, 0), 1); // None
        }
    }

    #[test]
    fn local_new_ex_supports_lives_symmetry_airdrop_storm_and_electro_shield() {
        let mut eng = WasmEngine::new();
        // 4 tanks, arena_balanced, team_mode, 3 lives, MirrorX (1), airdrop=true, storm_start=10
        assert_eq!(eng.local_new_ex(202604, 4, true, true, 3, 1, true, 10), 1);
        assert_eq!(eng.local_set_equipment(0, 3), 1); // ElectroShield

        // Verify initial snapshot has lives=3, electro_shield, and inactive storm countdown
        let len0 = eng.render_snapshot_json(0);
        assert!(len0 > 100);
        let json0 = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(json0.contains("\"lives\":3"));
        assert!(json0.contains("\"invuln_ticks\":0"));
        assert!(json0.contains("\"respawn_delay\":0"));
        assert!(json0.contains("\"kind\":\"electro_shield\""));
        assert!(json0.contains("\"charges_left\":3"));
        assert!(json0.contains("\"storm\":{\"x\":"));
        assert!(json0.contains("\"active\":false"));
        assert!(json0.contains("\"ticks_until_start\":10"));
        assert!(json0.contains("\"airdrops\":[]"));

        // Step 185 ticks so storm activates (>= 10) and first airdrop spawns (timer starts at 175)
        for _ in 0..185 {
            assert!(eng.local_step(0x00) > 0);
        }
        eng.render_snapshot_json(0);
        let json185 = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(json185.contains("\"active\":true"));
        assert!(json185.contains("\"airdrops\":[{\"x\":"));
        assert!(json185.contains("\"reward_kind\":\""));
        assert!(json185.contains("\"reward_name\":\""));

        // Also test Point180 symmetry (2) and storm disabled (0)
        assert_eq!(eng.local_new_ex(98765, 2, true, false, 5, 2, false, 0), 1);
        assert_eq!(eng.local.as_ref().unwrap().battle.lives_per_tank(), 5);
        assert_eq!(
            eng.local.as_ref().unwrap().battle.symmetry(),
            tank_core::MazeSymmetry::Point180
        );
        eng.render_snapshot_json(0);
        let json_p180 = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(json_p180.contains("\"lives\":5"));
        assert!(json_p180.contains("\"storm\":null"));
    }

    #[test]
    fn replay_wave_a0_headers_and_endgame_takeover() {
        let mut eng = WasmEngine::new();
        // Takeover before loading replay fails cleanly
        assert_eq!(eng.replay_takeover(0), 0);

        let seed = 8080u64;
        let tank_count = 4usize;
        let maze = MazeOptions::for_arena(tank_count);
        let mut opts = BattleOptions::arena(tank_count);
        opts.teams[0] = Some(1);
        opts.teams[1] = Some(1);
        opts.teams[2] = Some(2);
        opts.teams[3] = Some(2);
        opts.lives_per_tank = 3;
        opts.symmetry = tank_core::MazeSymmetry::MirrorX;
        opts.airdrop_enabled = true;
        opts.storm_start_tick = Some(500);
        opts.mine_limit_per_tank = Some(4);
        opts.mine_ttl_ticks = Some(300);

        let mut reference =
            Battle::new_random_round_with_options(tank_count, opts, Some(maze), seed).unwrap();
        let mut hex = String::new();
        let mut checksums = vec![reference.state_checksum()];
        for t in 0..40usize {
            let mut inputs = [TankInput::default(); 4];
            for (slot, inp) in inputs.iter_mut().enumerate() {
                inp.forward = (t + slot) % 4 < 2;
                inp.right = (t + slot) % 5 == 0;
                let _ = write!(hex, "{:02x}", encode_input_byte(*inp));
            }
            reference.step(&inputs).unwrap();
            checksums.push(reference.state_checksum());
        }

        let ttrep = format!(
            "TTREP_V1\nseed={seed}\ntanks={tank_count}\nmaze={}x{}:{}\nbots=Red1,Red2,Blue1,Blue2\nteams=1,1,2,2\nlives=3\nsymmetry=mirror_x\nairdrop=1\nstorm=500\nmine_limit=4\nmine_ttl=300\nhex={hex}\n",
            maze.width,
            maze.height,
            u8::from(maze.open_dead_ends),
        );

        assert_eq!(eng.replay_load(&ttrep), 40);
        assert_eq!(eng.replay_seek(25), 25);
        assert_eq!(
            eng.replay.as_ref().unwrap().battle().state_checksum(),
            checksums[25]
        );

        // Invalid slot fails
        assert_eq!(eng.replay_takeover(9), 0);

        // Takeover tank slot 1 at tick 25
        assert_eq!(eng.replay_takeover(1), 1);
        assert_eq!(eng.local.as_ref().unwrap().human_slot(), 1);
        assert_eq!(
            eng.local.as_ref().unwrap().battle.state_checksum(),
            checksums[25]
        );

        // Step 15 ticks in live takeover mode (slot 1 human, slots 0/2/3 Laika)
        for expected in 26..=40u32 {
            assert_eq!(eng.local_step(0x01), expected);
        }
        eng.render_snapshot_json(0);
        let live_json = std::str::from_utf8(eng.out_bytes()).unwrap();
        assert!(live_json.contains("\"viewer\":1"));
        assert!(live_json.contains("\"tick\":40"));
        assert!(live_json.contains("\"names\":[\"Red1\",\"Red2\",\"Blue1\",\"Blue2\"]"));

        // Original replay remains intact at tick 25 for seamless return
        assert_eq!(eng.replay.as_ref().unwrap().current_tick(), 25);
        assert_eq!(
            eng.replay.as_ref().unwrap().battle().state_checksum(),
            checksums[25]
        );
    }
}
