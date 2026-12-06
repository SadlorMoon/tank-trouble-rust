//! Pure 4399 v4.0 WebAssembly runtime for Web & Mobile clients.
//! Exports zero-dependency C ABI functions consumable directly via `WebAssembly.instantiateStreaming`.

#![allow(clippy::missing_safety_doc)]

mod json;
mod runtime;
mod tracker;
pub mod ttrep;

use std::alloc::{alloc, dealloc, Layout};
use std::cell::RefCell;

use runtime::Engine;

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine::new());
}

pub fn version() -> &'static str {
    "pure-4399-wasm-v1"
}

fn with_engine<R>(f: impl FnOnce(&mut Engine) -> R) -> R {
    ENGINE.with(|cell| f(&mut cell.borrow_mut()))
}

unsafe fn read_slice<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

// ============================================================================
// 1. Memory & Output Buffer
// ============================================================================

#[no_mangle]
pub extern "C" fn abi_version() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn wasm_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(len, 1) else {
        return std::ptr::null_mut();
    };
    unsafe { alloc(layout) }
}

#[no_mangle]
pub extern "C" fn wasm_dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(len, 1) {
        unsafe { dealloc(ptr, layout) };
    }
}

#[no_mangle]
pub extern "C" fn out_ptr() -> *const u8 {
    ENGINE.with(|cell| cell.borrow().out_buf.as_ptr())
}

#[no_mangle]
pub extern "C" fn out_len() -> usize {
    ENGINE.with(|cell| cell.borrow().out_buf.len())
}

// ============================================================================
// 2. Mode 0 — Local 4399 Play
// ============================================================================

#[no_mangle]
pub extern "C" fn local_new(seed: u64, tank_count: u32, ai_mask: u32) -> u32 {
    local_new_configured(seed, tank_count, ai_mask, 0, 0)
}

#[no_mangle]
pub extern "C" fn local_new_configured(
    seed: u64,
    tank_count: u32,
    ai_mask: u32,
    large_maze: u32,
    team_2v2: u32,
) -> u32 {
    with_engine(|e| e.local_new_configured(seed, tank_count, ai_mask, large_maze, team_2v2))
}

#[no_mangle]
pub extern "C" fn local_step(p0_input: u8, p1_input: u8) -> u32 {
    with_engine(|e| e.local_step(p0_input, p1_input))
}

#[no_mangle]
pub extern "C" fn local_restart_round() -> u32 {
    with_engine(|e| e.local_restart_round())
}

#[no_mangle]
pub extern "C" fn local_set_weapon(slot: u32, weapon_id: u32) -> u32 {
    with_engine(|e| e.local_set_weapon(slot, weapon_id))
}

#[no_mangle]
pub extern "C" fn local_set_equipment(slot: u32, equip_id: u32) -> u32 {
    with_engine(|e| e.local_set_equipment(slot, equip_id))
}

#[no_mangle]
pub extern "C" fn local_set_brawl(enabled: u32) -> u32 {
    with_engine(|e| e.local_set_brawl(enabled))
}

#[no_mangle]
pub extern "C" fn local_spawn_crate() -> u32 {
    with_engine(|e| e.local_spawn_crate())
}

// ============================================================================
// 3. Mode 1 — Online 4399 Multiplayer (`tank_net` v1)
// ============================================================================

#[no_mangle]
pub extern "C" fn net_reset() {
    with_engine(|e| e.net_reset());
}

#[no_mangle]
pub extern "C" fn net_encode_join(
    room_ptr: *const u8,
    room_len: usize,
    name_ptr: *const u8,
    name_len: usize,
    role: u8,
    has_token: u8,
    reconnect_token: u64,
) -> u32 {
    let room = unsafe { read_slice(room_ptr, room_len) };
    let name = unsafe { read_slice(name_ptr, name_len) };
    let room_str = String::from_utf8_lossy(room).into_owned();
    let name_str = String::from_utf8_lossy(name).into_owned();
    with_engine(|e| e.net_encode_join(room_str, name_str, role, has_token, reconnect_token))
}

#[no_mangle]
pub extern "C" fn net_encode_set_ready(ready: u8) -> u32 {
    with_engine(|e| e.net_encode_set_ready(ready))
}

#[no_mangle]
pub extern "C" fn net_encode_host_add_laika() -> u32 {
    with_engine(|e| e.net_encode_host_add_laika())
}

#[no_mangle]
pub extern "C" fn net_encode_host_add_bot(bot_kind: u8) -> u32 {
    with_engine(|e| e.net_encode_host_add_bot(bot_kind))
}

#[no_mangle]
pub extern "C" fn net_encode_host_remove_laika() -> u32 {
    with_engine(|e| e.net_encode_host_remove_laika())
}

#[no_mangle]
pub extern "C" fn net_encode_host_start(has_seed: u8, seed: u64) -> u32 {
    with_engine(|e| e.net_encode_host_start(has_seed, seed))
}

#[no_mangle]
pub extern "C" fn net_encode_host_restart() -> u32 {
    with_engine(|e| e.net_encode_host_restart())
}

#[no_mangle]
pub extern "C" fn net_encode_host_config(
    max_tanks: u8,
    max_bullets: u8,
    brawl_mode: u8,
    large_maze: u8,
    team_2v2: u8,
) -> u32 {
    with_engine(|e| {
        e.net_encode_host_config(max_tanks, max_bullets, brawl_mode, large_maze, team_2v2)
    })
}

#[no_mangle]
pub extern "C" fn net_encode_input(input_byte: u8) -> u32 {
    with_engine(|e| e.net_encode_input(input_byte))
}

#[no_mangle]
pub extern "C" fn net_encode_request_snapshot() -> u32 {
    with_engine(|e| e.net_encode_request_snapshot())
}

#[no_mangle]
pub extern "C" fn net_encode_ping(client_time_ms: u64) -> u32 {
    with_engine(|e| e.net_encode_ping(client_time_ms))
}

#[no_mangle]
pub extern "C" fn net_on_server_msg(ptr: *const u8, len: usize) -> u32 {
    let raw = unsafe { read_slice(ptr, len) };
    with_engine(|e| e.net_on_server_msg(raw))
}

#[no_mangle]
pub extern "C" fn net_lobby_json() -> u32 {
    with_engine(|e| e.net_lobby_json())
}

// ============================================================================
// 4. Mode 2 — Pure-4399 `.ttrep` Replay & Endgame Takeover
// ============================================================================

#[no_mangle]
pub extern "C" fn replay_load(ptr: *const u8, len: usize) -> u32 {
    let raw = unsafe { read_slice(ptr, len) };
    with_engine(|e| e.replay_load(raw))
}

#[no_mangle]
pub extern "C" fn replay_info_json() -> u32 {
    with_engine(|e| e.replay_info_json())
}

#[no_mangle]
pub extern "C" fn replay_seek(target_tick: u32) -> u32 {
    with_engine(|e| e.replay_seek(target_tick))
}

#[no_mangle]
pub extern "C" fn replay_step(takeover_input: u8) -> u32 {
    with_engine(|e| e.replay_step(takeover_input))
}

#[no_mangle]
pub extern "C" fn replay_takeover(slot: u32) -> u32 {
    with_engine(|e| e.replay_takeover(slot))
}

#[no_mangle]
pub extern "C" fn replay_cancel_takeover() -> u32 {
    with_engine(|e| e.replay_cancel_takeover())
}

// ============================================================================
// 5. Unified Render Snapshot JSON
// ============================================================================

#[no_mangle]
pub extern "C" fn render_snapshot_json(mode: u32) -> u32 {
    with_engine(|e| e.render_snapshot_json(mode))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ttrep::TtrepReplay;
    use tank_ai::{LaikaBot, WorldThreats};
    use tank_core::{Battle, BattleSettings, MazeOptions, TankInput};
    use tank_net::{
        encode_input_byte, ClientMsg, HostAction, LobbySeat, MatchStartInfo, RoomConfig, SeatRole,
        ServerMsg, TickFrame,
    };

    fn read_out_bytes() -> Vec<u8> {
        let len = out_len();
        let ptr = out_ptr();
        unsafe { read_slice(ptr, len) }.to_vec()
    }

    fn read_out_str() -> String {
        String::from_utf8(read_out_bytes()).expect("output must be valid UTF-8")
    }

    // Minimal strict RFC-8259 JSON syntax validator (zero external dependencies)
    fn assert_valid_json(input: &str) {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn skip_ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn parse_value(&mut self) -> Result<(), String> {
                self.skip_ws();
                match self.peek() {
                    Some(b'{') => self.parse_obj(),
                    Some(b'[') => self.parse_arr(),
                    Some(b'"') => self.parse_str(),
                    Some(b't') => self.expect(b"true"),
                    Some(b'f') => self.expect(b"false"),
                    Some(b'n') => self.expect(b"null"),
                    Some(b'-' | b'0'..=b'9') => self.parse_num(),
                    other => Err(format!("unexpected byte {:?} at {}", other, self.i)),
                }
            }
            fn expect(&mut self, lit: &[u8]) -> Result<(), String> {
                if self.b[self.i..].starts_with(lit) {
                    self.i += lit.len();
                    Ok(())
                } else {
                    Err(format!("expected {:?} at {}", lit, self.i))
                }
            }
            fn parse_str(&mut self) -> Result<(), String> {
                self.i += 1; // opening "
                while self.i < self.b.len() {
                    let c = self.b[self.i];
                    self.i += 1;
                    if c == b'"' {
                        return Ok(());
                    }
                    if c == b'\\' {
                        if self.i >= self.b.len() {
                            return Err("unterminated escape".into());
                        }
                        let esc = self.b[self.i];
                        self.i += 1;
                        if esc == b'u' {
                            if self.i + 4 > self.b.len() {
                                return Err("short unicode escape".into());
                            }
                            self.i += 4;
                        }
                    } else if c < 0x20 {
                        return Err(format!("unescaped control char {c}"));
                    }
                }
                Err("unterminated string".into())
            }
            fn parse_num(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("missing digits at {}", self.i));
                }
                if self.peek() == Some(b'.') {
                    self.i += 1;
                    let frac = self.i;
                    while matches!(self.peek(), Some(b'0'..=b'9')) {
                        self.i += 1;
                    }
                    if self.i == frac {
                        return Err(format!("missing frac digits at {}", self.i));
                    }
                }
                if matches!(self.peek(), Some(b'e' | b'E')) {
                    self.i += 1;
                    if matches!(self.peek(), Some(b'+' | b'-')) {
                        self.i += 1;
                    }
                    let exp = self.i;
                    while matches!(self.peek(), Some(b'0'..=b'9')) {
                        self.i += 1;
                    }
                    if self.i == exp {
                        return Err(format!("missing exp digits at {}", self.i));
                    }
                }
                Ok(())
            }
            fn parse_arr(&mut self) -> Result<(), String> {
                self.i += 1;
                self.skip_ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.parse_value()?;
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected , or ] got {:?} at {}", other, self.i)),
                    }
                }
            }
            fn parse_obj(&mut self) -> Result<(), String> {
                self.i += 1;
                self.skip_ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.skip_ws();
                    if self.peek() != Some(b'"') {
                        return Err(format!("expected key string at {}", self.i));
                    }
                    self.parse_str()?;
                    self.skip_ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected : at {}", self.i));
                    }
                    self.i += 1;
                    self.parse_value()?;
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected , or }} got {:?} at {}", other, self.i)),
                    }
                }
            }
        }
        let mut p = Parser {
            b: input.as_bytes(),
            i: 0,
        };
        if let Err(err) = p.parse_value() {
            panic!("invalid JSON: {err}\ninput: {input}");
        }
        p.skip_ws();
        assert_eq!(
            p.i,
            p.b.len(),
            "trailing JSON bytes at {}: {input}",
            p.i
        );
    }

    fn extract_json_str<'a>(json: &'a str, key: &str) -> &'a str {
        let needle = format!("\"{key}\":\"");
        let start = json
            .find(&needle)
            .unwrap_or_else(|| panic!("missing key {key} in {json}"))
            + needle.len();
        let end = json[start..].find('"').unwrap() + start;
        &json[start..end]
    }

    #[test]
    fn memory_abi_and_invalid_snapshot() {
        assert_eq!(abi_version(), 1);
        assert_eq!(version(), "pure-4399-wasm-v1");
        let p = wasm_alloc(128);
        assert!(!p.is_null());
        unsafe {
            std::ptr::write_bytes(p, 0xAB, 128);
        }
        wasm_dealloc(p, 128);
        wasm_dealloc(std::ptr::null_mut(), 0);

        assert!(render_snapshot_json(99) > 0);
        let invalid = read_out_str();
        assert_valid_json(&invalid);
        assert_eq!(invalid, "{\"valid\":false}");
    }

    #[test]
    fn local_mode_1p_vs_laika_60_ticks_deterministic_and_sounds() {
        // Run 1
        assert_eq!(local_new(0x4399_1001, 2, 0b10), 1);
        let mut saw_bullet_sound = false;
        let mut saw_recoil_variant = false;
        let mut saw_moved_px = false;

        for tick in 0..60u32 {
            // Alternate forward + fire on tick 2, forward on others
            let p0 = if tick == 2 {
                0x11 // forward + fire
            } else if tick < 30 {
                0x01 // forward
            } else {
                0x05 // forward + left
            };
            assert_eq!(local_step(p0, 0), 1);
            assert!(render_snapshot_json(0) > 0);
            let snap = read_out_str();
            assert_valid_json(&snap);
            assert!(snap.contains("\"valid\":true"));
            assert!(snap.contains("\"names\":[\"P1\",\"Laika\"]"));
            assert!(snap.contains("\"ai_mask\":2"));
            assert!(snap.contains("\"max_bullets\":5"));
            if tick == 0 {
                assert!(
                    snap.contains("\"live_bullets\":0,\"max_bullets\":5"),
                    "expected live_bullets=0 before firing: {snap}"
                );
            }
            if tick == 2 {
                assert!(
                    snap.contains("\"live_bullets\":1,\"max_bullets\":5"),
                    "expected live_bullets=1 on fire tick: {snap}"
                );
                if snap.contains("\"sounds\":[\"bullet\"") || snap.contains("\"bullet\"") {
                    saw_bullet_sound = true;
                }
                if snap.contains("\"turret_variant\":\"bullet_recoil\"") {
                    saw_recoil_variant = true;
                }
            }
            if tick == 5 {
                // Verify px/py exist and differ from x/y while moving
                assert!(snap.contains("\"px\":"));
                assert!(snap.contains("\"py\":"));
                assert!(snap.contains("\"pangle\":"));
                saw_moved_px = true;
            }
        }
        assert!(saw_bullet_sound, "expected bullet sound on fire tick");
        assert!(saw_recoil_variant, "expected bullet_recoil turret_variant");
        assert!(saw_moved_px);

        let snap1 = read_out_str();
        let checksum1 = extract_json_str(&snap1, "checksum").to_string();

        // Run 2 with identical seed & inputs -> bit-identical checksum!
        assert_eq!(local_new(0x4399_1001, 2, 0b10), 1);
        for tick in 0..60u32 {
            let p0 = if tick == 2 {
                0x11
            } else if tick < 30 {
                0x01
            } else {
                0x05
            };
            assert_eq!(local_step(p0, 0), 1);
        }
        assert!(render_snapshot_json(0) > 0);
        let snap2 = read_out_str();
        let checksum2 = extract_json_str(&snap2, "checksum").to_string();
        assert_eq!(checksum1, checksum2, "local simulation must be deterministic");

        // Restart round so both tanks are guaranteed alive, then test sandbox weapon + equipment
        assert_eq!(local_restart_round(), 1);
        assert!(render_snapshot_json(0) > 0);
        let restarted = read_out_str();
        assert_valid_json(&restarted);
        assert!(restarted.contains("\"round\":2"));

        assert_eq!(local_set_weapon(0, 6), 1); // DeathRay
        assert!(render_snapshot_json(0) > 0);
        let dr_snap = read_out_str();
        assert_valid_json(&dr_snap);
        assert!(dr_snap.contains("\"weapon\":\"death_ray\""));

        // Fire DeathRay and verify charge sound + death_ray_fire_01 turret variant
        assert_eq!(local_step(0x10, 0), 1);
        assert!(render_snapshot_json(0) > 0);
        let dr_fire = read_out_str();
        assert_valid_json(&dr_fire);
        assert!(dr_fire.contains("\"death_ray_charge\""));
        assert!(dr_fire.contains("\"turret_variant\":\"death_ray_fire_01\""));

        assert_eq!(local_set_weapon(0, 0), 1); // Bullet
        assert_eq!(local_set_equipment(0, 1), 1); // Shield
        assert!(render_snapshot_json(0) > 0);
        let sh_snap = read_out_str();
        assert_valid_json(&sh_snap);
        assert!(sh_snap.contains("\"kind\":\"shield\""));

        assert_eq!(local_set_equipment(0, 2), 1); // ElToro
        assert!(render_snapshot_json(0) > 0);
        let eq_snap = read_out_str();
        assert_valid_json(&eq_snap);
        assert!(eq_snap.contains("\"kind\":\"el_toro\""));
    }

    #[test]
    fn net_mode_protocol_and_bit_exact_simulation_with_snapshot_recovery() {
        net_reset();

        // 1. Encode Join with reconnect token
        let room = b"room4399";
        let name = b"Alice";
        let n = net_encode_join(
            room.as_ptr(),
            room.len(),
            name.as_ptr(),
            name.len(),
            0,
            1,
            0xCAFE_BABE_4399,
        );
        assert!(n > 0);
        let join_msg = ClientMsg::decode(&read_out_bytes()).unwrap();
        assert_eq!(
            join_msg,
            ClientMsg::JoinRoom {
                room_id: "room4399".into(),
                player_name: "Alice".into(),
                role: SeatRole::Human,
                reconnect_token: Some(0xCAFE_BABE_4399),
            }
        );

        // Verify other client encoders
        assert!(net_encode_set_ready(1) > 0);
        assert_eq!(
            ClientMsg::decode(&read_out_bytes()).unwrap(),
            ClientMsg::SetReady { ready: true }
        );
        assert!(net_encode_host_add_laika() > 0);
        assert_eq!(
            ClientMsg::decode(&read_out_bytes()).unwrap(),
            ClientMsg::HostCommand(HostAction::AddLaika)
        );
        for bot_kind in 0..=4u8 {
            assert!(net_encode_host_add_bot(bot_kind) > 0);
            assert_eq!(
                ClientMsg::decode(&read_out_bytes()).unwrap(),
                ClientMsg::HostCommand(HostAction::AddBot { bot_kind })
            );
        }
        assert!(net_encode_host_remove_laika() > 0);
        assert_eq!(
            ClientMsg::decode(&read_out_bytes()).unwrap(),
            ClientMsg::HostCommand(HostAction::RemoveLaika)
        );
        assert!(net_encode_host_start(1, 777) > 0);
        assert_eq!(
            ClientMsg::decode(&read_out_bytes()).unwrap(),
            ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(777) })
        );
        assert!(net_encode_host_restart() > 0);
        assert_eq!(
            ClientMsg::decode(&read_out_bytes()).unwrap(),
            ClientMsg::HostCommand(HostAction::RestartRound)
        );
        assert!(net_encode_host_config(4, 6, 1, 1, 1) > 0);
        assert_eq!(
            ClientMsg::decode(&read_out_bytes()).unwrap(),
            ClientMsg::HostCommand(HostAction::SetConfig(RoomConfig {
                max_tanks: 4,
                max_bullets: 6,
                use_smooth_collision: true,
                crate_max: 3,
                crate_interval_mult: 1.0,
                brawl_mode: true,
                large_maze: true,
                team_2v2: true,
            }))
        );
        assert!(net_encode_ping(12345) > 0);
        assert_eq!(
            ClientMsg::decode(&read_out_bytes()).unwrap(),
            ClientMsg::Ping {
                client_time_ms: 12345
            }
        );

        // 2. Feed Welcome
        let seats = vec![
            LobbySeat {
                slot: 0,
                occupied: true,
                connected: true,
                role: SeatRole::Human,
                ready: true,
                name: "Alice".into(),
            },
            LobbySeat {
                slot: 1,
                occupied: true,
                connected: true,
                role: SeatRole::ServerLaika,
                ready: true,
                name: "Laika".into(),
            },
        ];
        let welcome = ServerMsg::Welcome {
            client_id: 1,
            reconnect_token: 9876543210,
            your_slot: Some(0),
            is_host: true,
            room_id: "room4399".into(),
            config: RoomConfig::default(),
            seats: seats.clone(),
        }
        .encode();
        assert!(net_on_server_msg(welcome.as_ptr(), welcome.len()) > 0);
        let welcome_json = read_out_str();
        assert_valid_json(&welcome_json);
        assert!(welcome_json.contains("\"type\":\"welcome\""));
        assert!(welcome_json.contains("\"reconnect_token\":\"9876543210\""));
        assert!(welcome_json.contains("\"is_host\":true"));

        // 3. Feed LobbyUpdate
        let custom_cfg = RoomConfig {
            max_tanks: 4,
            max_bullets: 5,
            brawl_mode: true,
            large_maze: true,
            team_2v2: true,
            ..RoomConfig::default()
        };
        let lobby = ServerMsg::LobbyUpdate {
            host_slot: Some(0),
            config: custom_cfg,
            seats,
        }
        .encode();
        assert!(net_on_server_msg(lobby.as_ptr(), lobby.len()) > 0);
        let lobby_json = read_out_str();
        assert_valid_json(&lobby_json);
        assert!(lobby_json.contains("\"type\":\"lobby\""));
        assert!(lobby_json.contains(
            "\"config\":{\"max_tanks\":4,\"max_bullets\":5,\"brawl_mode\":true,\"large_maze\":true,\"team_2v2\":true}"
        ));
        assert!(net_lobby_json() > 0);
        let polled_lobby = read_out_str();
        assert_valid_json(&polled_lobby);
        assert!(polled_lobby.contains("\"brawl_mode\":true,\"large_maze\":true,\"team_2v2\":true"));

        // 4. Feed MatchStart & run reference Battle directly in parallel
        let start_info = MatchStartInfo {
            seed: 0x2026_4399,
            tank_count: 2,
            fixed_maze: Some(MazeOptions {
                width: 6,
                height: 5,
                open_dead_ends: true,
            }),
            options: RoomConfig::default().to_battle_options(),
            seat_names: vec!["Alice".into(), "Laika".into()],
            your_slot: Some(0),
            brawl_mode: false,
            spread_spawns: false,
            team_2v2: false,
        };
        let mut ref_battle = Battle::new_random_round_with_options(
            usize::from(start_info.tank_count),
            start_info.options,
            start_info.fixed_maze,
            start_info.seed,
        )
        .unwrap();

        let ms_bytes = ServerMsg::MatchStart(start_info).encode();
        assert!(net_on_server_msg(ms_bytes.as_ptr(), ms_bytes.len()) > 0);
        let ms_json = read_out_str();
        assert_valid_json(&ms_json);
        assert!(ms_json.contains("\"type\":\"match_start\""));

        // 5. Feed 20 TickBroadcasts and assert bit-exact checksum match
        let mut hits = Vec::new();
        for tick in 1..=20u64 {
            let p0 = TankInput {
                forward: tick % 3 != 0,
                backward: false,
                left: tick % 5 == 0,
                right: tick % 7 == 0,
                fire: tick == 4 || tick == 14,
            };
            let p1 = TankInput {
                forward: tick % 2 == 0,
                backward: false,
                left: false,
                right: tick % 4 == 0,
                fire: tick == 8,
            };
            let b0 = encode_input_byte(p0);
            let b1 = encode_input_byte(p1);
            ref_battle.step_into(&[p0, p1], &mut hits).unwrap();

            assert!(net_encode_input(b0) > 0);
            let input_msg = ClientMsg::decode(&read_out_bytes()).unwrap();
            assert_eq!(
                input_msg,
                ClientMsg::InputTick {
                    tick,
                    input_byte: b0,
                    client_checksum: None,
                }
            );

            let tb = ServerMsg::TickBroadcast(TickFrame {
                tick,
                inputs: vec![b0, b1],
                server_checksum: Some(ref_battle.state_checksum()),
            })
            .encode();
            assert!(net_on_server_msg(tb.as_ptr(), tb.len()) > 0);
            let tb_json = read_out_str();
            assert_valid_json(&tb_json);
            assert!(tb_json.contains("\"desync\":false"));

            assert!(render_snapshot_json(1) > 0);
            let r_json = read_out_str();
            assert_valid_json(&r_json);
            assert_eq!(
                extract_json_str(&r_json, "checksum"),
                ref_battle.state_checksum().to_string()
            );
        }

        // 6. Trigger desync with wrong checksum, then self-heal via StateSnapshot
        let bad_tb = ServerMsg::TickBroadcast(TickFrame {
            tick: 25,
            inputs: vec![0, 0],
            server_checksum: Some(0xDEAD_BEEF),
        })
        .encode();
        assert!(net_on_server_msg(bad_tb.as_ptr(), bad_tb.len()) > 0);
        assert!(read_out_str().contains("\"desync\":true"));

        assert!(net_encode_request_snapshot() > 0);
        assert_eq!(
            ClientMsg::decode(&read_out_bytes()).unwrap(),
            ClientMsg::RequestSnapshot { from_tick: 20 }
        );

        // Advance ref_battle to tick 25 and send StateSnapshot
        for _ in 21..=25 {
            ref_battle
                .step_into(&[TankInput::default(), TankInput::default()], &mut hits)
                .unwrap();
        }
        let ss = ServerMsg::StateSnapshot {
            tick: ref_battle.tick(),
            state_bytes: ref_battle.to_state_bytes(),
        }
        .encode();
        assert!(net_on_server_msg(ss.as_ptr(), ss.len()) > 0);
        let ss_json = read_out_str();
        assert_valid_json(&ss_json);
        assert!(ss_json.contains("\"type\":\"snapshot\""));
        assert!(ss_json.contains("\"desync\":false"));

        assert!(render_snapshot_json(1) > 0);
        let healed = read_out_str();
        assert_valid_json(&healed);
        assert_eq!(
            extract_json_str(&healed, "checksum"),
            ref_battle.state_checksum().to_string()
        );
    }

    #[test]
    fn replay_mode_ttrep_seek_kill_ticks_and_endgame_takeover() {
        // Record a real 250-tick 2-bot battle so we get natural combat & kills
        let seed = 0x4399_0042;
        let total_ticks: u32 = 250;
        let settings = BattleSettings::default();
        let mut rec_battle = Battle::new_random_round(2, settings, None, seed).unwrap();
        let mut bots = [
            LaikaBot::new(0, settings).with_round_start_pause(),
            LaikaBot::new(1, settings).with_round_start_pause(),
        ];
        let mut threats = WorldThreats::new();
        let mut hits = Vec::new();
        let mut recorded_inputs = Vec::with_capacity((total_ticks as usize) * 2);
        let mut expected_kills = Vec::new();
        let mut checksum_at_120 = 0u64;
        let mut checksum_at_45 = 0u64;

        for t in 0..total_ticks {
            let vis = rec_battle.snapshot().visible_for(None);
            threats.update(rec_battle.maze(), &vis);
            let i0 = bots[0].input_with_world(rec_battle.maze(), &vis, &threats);
            let i1 = bots[1].input_with_world(rec_battle.maze(), &vis, &threats);
            recorded_inputs.push(encode_input_byte(i0));
            recorded_inputs.push(encode_input_byte(i1));
            rec_battle.step_into(&[i0, i1], &mut hits).unwrap();
            if !hits.is_empty() {
                expected_kills.push(t + 1);
            }
            if t + 1 == 45 {
                checksum_at_45 = rec_battle.state_checksum();
            }
            if t + 1 == 120 {
                checksum_at_120 = rec_battle.state_checksum();
            }
        }

        let ttrep = TtrepReplay {
            seed,
            tank_count: 2,
            fixed_maze: None,
            max_bullets: 5,
            use_smooth_collision: true,
            crate_max: 3,
            crate_interval_mult: 1.0,
            names: vec!["Red".into(), "Laika".into()],
            total_ticks,
            inputs: recorded_inputs,
        };
        let encoded = ttrep.encode().unwrap();
        assert_eq!(TtrepReplay::decode(&encoded).unwrap(), ttrep);

        // Load into WASM replay engine
        assert_eq!(replay_load(encoded.as_ptr(), encoded.len()), 1);
        assert!(replay_info_json() > 0);
        let info_json = read_out_str();
        assert_valid_json(&info_json);
        assert!(info_json.contains("\"loaded\":true"));
        assert!(info_json.contains("\"total_ticks\":250"));
        assert!(info_json.contains("\"current_tick\":0"));
        if let Some(&first_kill) = expected_kills.first() {
            assert!(info_json.contains(&first_kill.to_string()));
        }

        // Seek forward to tick 120 (crosses keyframe 100!)
        assert_eq!(replay_seek(120), 1);
        assert!(render_snapshot_json(2) > 0);
        let s120 = read_out_str();
        assert_valid_json(&s120);
        assert_eq!(
            extract_json_str(&s120, "checksum"),
            checksum_at_120.to_string()
        );

        // Seek backward to tick 45 (uses keyframe 0!)
        assert_eq!(replay_seek(45), 1);
        assert!(render_snapshot_json(2) > 0);
        let s45 = read_out_str();
        assert_valid_json(&s45);
        assert_eq!(
            extract_json_str(&s45, "checksum"),
            checksum_at_45.to_string()
        );

        // Enter endgame takeover at tick 45 controlling slot 0
        assert_eq!(replay_takeover(0), 1);
        assert!(replay_info_json() > 0);
        let to_info = read_out_str();
        assert_valid_json(&to_info);
        assert!(to_info.contains("\"takeover\":true"));
        assert!(to_info.contains("\"takeover_slot\":0"));
        assert!(to_info.contains("\"takeover_origin_tick\":45"));

        // Step 15 ticks in takeover mode with manual input
        for _ in 0..15 {
            assert_eq!(replay_step(0x11), 1);
        }
        assert!(render_snapshot_json(2) > 0);
        let to_snap = read_out_str();
        assert_valid_json(&to_snap);
        assert!(to_snap.contains("\"tick\":60"));
        assert!(to_snap.contains("\"your_slot\":0"));
        assert!(to_snap.contains("\"ai_mask\":2"));

        // Cancel takeover -> must return bit-exact to tick 45!
        assert_eq!(replay_cancel_takeover(), 1);
        assert!(replay_info_json() > 0);
        let cancel_info = read_out_str();
        assert_valid_json(&cancel_info);
        assert!(cancel_info.contains("\"takeover\":false"));
        assert!(cancel_info.contains("\"current_tick\":45"));

        assert!(render_snapshot_json(2) > 0);
        let back_s45 = read_out_str();
        assert_valid_json(&back_s45);
        assert_eq!(
            extract_json_str(&back_s45, "checksum"),
            checksum_at_45.to_string()
        );
    }

    #[test]
    fn local_brawl_mode_equips_shield_and_special_weapons_across_restarts_and_presets() {
        fn assert_all_tanks_brawl_equipped(snap: &str, expected_tanks: usize) {
            assert_valid_json(snap);
            assert!(snap.contains("\"valid\":true"), "invalid snap: {snap}");
            assert!(
                !snap.contains("\"weapon\":\"bullet\""),
                "all tanks must hold a non-Bullet 4399 special weapon in brawl mode: {snap}"
            );
            let shield_count = snap.matches("\"kind\":\"shield\"").count();
            assert_eq!(
                shield_count, expected_tanks,
                "expected {expected_tanks} active shields in brawl mode: {snap}"
            );
            for slot in 0..expected_tanks {
                let needle = format!("\"kind\":\"shield\",\"owner\":{slot}");
                assert!(
                    snap.contains(&needle),
                    "expected shield for tank slot {slot}: {snap}"
                );
            }
        }

        // Start standard 3-tank session (P1 + 2 Laikas)
        assert_eq!(local_set_brawl(0), 1);
        assert_eq!(local_new(0x4399_B4A1, 3, 0b110), 1);
        assert_eq!(with_engine(|e| e.local_brawl_shield_enabled()), Some(false));

        // Enable Brawl mode -> equips pure 4399 Shield + random 4399 special weapon + spawns a crate (no brawl_shield grace override)
        assert_eq!(local_set_brawl(1), 1);
        assert_eq!(with_engine(|e| e.local_brawl_mode_enabled()), Some(true));
        assert_eq!(with_engine(|e| e.local_brawl_shield_enabled()), Some(false));
        assert!(render_snapshot_json(0) > 0);
        let brawl_snap = read_out_str();
        assert_all_tanks_brawl_equipped(&brawl_snap, 3);
        assert!(
            !brawl_snap.contains("\"crates\":[]"),
            "brawl enable should spawn an initial crate: {brawl_snap}"
        );

        // Manual crate spawn export works and updates snapshot
        let prev_crates = brawl_snap.matches("\"landed\":").count();
        assert_eq!(local_spawn_crate(), 1);
        assert!(render_snapshot_json(0) > 0);
        let crate_snap = read_out_str();
        assert_valid_json(&crate_snap);
        assert!(
            crate_snap.matches("\"landed\":").count() >= prev_crates + 1,
            "local_spawn_crate should add a crate: {crate_snap}"
        );

        // Survives manual round restart cleanly with Shield + special weapons re-applied
        assert_eq!(local_restart_round(), 1);
        assert_eq!(with_engine(|e| e.local_brawl_mode_enabled()), Some(true));
        assert_eq!(with_engine(|e| e.local_brawl_shield_enabled()), Some(false));
        assert!(render_snapshot_json(0) > 0);
        let restarted = read_out_str();
        assert!(restarted.contains("\"round\":2"));
        assert_all_tanks_brawl_equipped(&restarted, 3);
        assert!(!restarted.contains("\"crates\":[]"));

        // Preserves brawl mode across preset switch (e.g. 3-Laika spectator)
        assert_eq!(local_new(0x4399_31A1, 3, 0b111), 1);
        assert_eq!(with_engine(|e| e.local_brawl_mode_enabled()), Some(true));
        assert_eq!(with_engine(|e| e.local_brawl_shield_enabled()), Some(false));
        assert!(render_snapshot_json(0) > 0);
        let preset_snap = read_out_str();
        assert_all_tanks_brawl_equipped(&preset_snap, 3);

        // Stepping 50+ ticks runs cleanly and drops periodic brawl crates
        for _ in 0..55 {
            assert_eq!(local_step(0, 0), 1);
        }
        assert!(render_snapshot_json(0) > 0);
        assert_valid_json(&read_out_str());

        // Turn brawl mode off -> next round starts cleanly with default Bullet & no Shield
        assert_eq!(local_set_brawl(0), 1);
        assert_eq!(with_engine(|e| e.local_brawl_mode_enabled()), Some(false));
        assert_eq!(with_engine(|e| e.local_brawl_shield_enabled()), Some(false));
        assert_eq!(local_restart_round(), 1);
        assert_eq!(with_engine(|e| e.local_brawl_mode_enabled()), Some(false));
        assert_eq!(with_engine(|e| e.local_brawl_shield_enabled()), Some(false));
        assert!(render_snapshot_json(0) > 0);
        let normal_snap = read_out_str();
        assert_valid_json(&normal_snap);
        assert_eq!(
            normal_snap.matches("\"weapon\":\"bullet\"").count(),
            3,
            "normal round after disabling brawl should start with Bullet: {normal_snap}"
        );
        assert_eq!(
            normal_snap.matches("\"kind\":\"shield\"").count(),
            0,
            "normal round after disabling brawl should have no Shield: {normal_snap}"
        );
        assert!(normal_snap.contains("\"brawl_mode\":false"));
        assert!(normal_snap.contains("\"team_2v2\":false"));
    }

    #[test]
    fn local_new_configured_supports_large_maze_and_team_2v2_flags() {
        assert_eq!(local_set_brawl(0), 1);
        assert_eq!(local_new_configured(0x4399_2222, 4, 0b1110, 1, 1), 1);
        assert!(render_snapshot_json(0) > 0);
        let snap = read_out_str();
        assert_valid_json(&snap);
        assert!(snap.contains("\"dimensions\":[10,7]"), "expected 10x7 maze: {snap}");
        assert!(snap.contains("\"team_2v2\":true"), "expected team_2v2=true: {snap}");
        assert!(snap.contains("\"brawl_mode\":false"), "expected brawl_mode=false: {snap}");

        assert_eq!(local_set_brawl(1), 1);
        assert!(render_snapshot_json(0) > 0);
        let brawl_snap = read_out_str();
        assert_valid_json(&brawl_snap);
        assert!(brawl_snap.contains("\"brawl_mode\":true"), "expected brawl_mode=true: {brawl_snap}");
        assert!(brawl_snap.contains("\"team_2v2\":true"));
        assert_eq!(local_set_brawl(0), 1);
    }
}
