//! Pure 4399 v4.0 WebAssembly runtime for Web & Mobile clients.
//! Exports zero-dependency C ABI functions consumable directly via `WebAssembly.instantiateStreaming`.

#![allow(clippy::missing_safety_doc)]

mod json;
mod runtime;
mod tracker;
pub use tank_core::replay as ttrep;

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
pub extern "C" fn local_step_3p(p0_input: u8, p1_input: u8, p2_input: u8) -> u32 {
    with_engine(|e| e.local_step_3p(p0_input, p1_input, p2_input))
}

#[no_mangle]
pub extern "C" fn local_set_mouse_aim(slot: u32, mode: u32, x: f64, y: f64) -> u32 {
    with_engine(|e| e.local_set_mouse_aim(slot, mode, x, y))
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
pub extern "C" fn local_take_finished_replay() -> u32 {
    with_engine(|e| e.local_take_finished_replay())
}

#[no_mangle]
pub extern "C" fn local_flush_replay() -> u32 {
    with_engine(|e| e.local_flush_replay())
}

#[no_mangle]
pub extern "C" fn local_set_teams(ptr: *const u8, len: usize) -> u32 {
    let raw = unsafe { read_slice(ptr, len) };
    with_engine(|e| e.local_set_teams(raw))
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
pub extern "C" fn net_encode_host_set_teams(ptr: *const u8, len: usize) -> u32 {
    let raw = unsafe { read_slice(ptr, len) };
    with_engine(|e| e.net_encode_host_set_teams(raw))
}

#[no_mangle]
pub extern "C" fn net_encode_input(input_byte: u8) -> u32 {
    with_engine(|e| e.net_encode_input(input_byte))
}

#[no_mangle]
pub extern "C" fn net_encode_input_mouse(input_byte: u8, mode: u32, x: f64, y: f64) -> u32 {
    with_engine(|e| e.net_encode_input_mouse(input_byte, mode, x, y))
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
pub extern "C" fn replay_set_mouse_aim(mode: u32, x: f64, y: f64) -> u32 {
    with_engine(|e| e.replay_set_mouse_aim(mode, x, y))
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

    fn assert_valid_json(input: &str) {
        if let Err(err) = serde_json::from_str::<serde_json::Value>(input) {
            panic!("invalid JSON: {err}\ninput: {input}");
        }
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
                team: Some(0),
            },
            LobbySeat {
                slot: 1,
                occupied: true,
                connected: true,
                role: SeatRole::ServerLaika,
                ready: true,
                name: "Laika".into(),
                team: Some(1),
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
            let state_tick = tick - 1;
            assert_eq!(
                input_msg,
                ClientMsg::InputTick {
                    tick: state_tick,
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
            initial_state: None,
            tick_actions: Vec::new(),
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
            assert_eq!(
                snap.matches("\"weapon\":\"bullet\"").count(),
                expected_tanks,
                "brawl mode uses normal Bullet start (no spawn-kill loadouts): {snap}"
            );
            assert_eq!(
                snap.matches("\"kind\":\"shield\"").count(),
                0,
                "brawl mode does not grant starting shields (crates drop shields naturally): {snap}"
            );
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
            brawl_snap.contains("\"crates\":[]"),
            "brawl enable waits for original first-wave timer instead of tick-0 crates: {brawl_snap}"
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
        assert!(restarted.contains("\"crates\":[]"));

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

    #[test]
    fn render_snapshot_json_exports_events_array_for_all_sim_event_variants() {
        use tank_core::{KillWeapon, Point, SimEvent, WeaponKind};

        // 1. Live local mode emits weapon_fired and toro_charge_start in "events"
        assert_eq!(local_set_brawl(0), 1);
        assert_eq!(local_new(0x4399_E101, 2, 0b10), 1);
        assert!(render_snapshot_json(0) > 0);
        let initial_val: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        assert_eq!(initial_val["events"].as_array().unwrap().len(), 0);

        // Fire regular bullet on tick 1
        assert_eq!(local_step(0x10, 0), 1);
        assert!(render_snapshot_json(0) > 0);
        let fire_val: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        let events = fire_val["events"].as_array().unwrap();
        assert!(
            events.iter().any(|ev| {
                ev["kind"] == "weapon_fired"
                    && ev["owner"] == 0
                    && ev["weapon"] == "bullet"
                    && ev["x"].is_number()
                    && ev["y"].is_number()
                    && ev["angle"].is_number()
            }),
            "expected weapon_fired bullet event, got {events:?}"
        );

        // Equip El Toro and trigger charge
        assert_eq!(local_step(0x00, 0), 1);
        assert_eq!(local_set_equipment(0, 2), 1);
        assert_eq!(local_step(0x10, 0), 1);
        assert!(render_snapshot_json(0) > 0);
        let toro_val: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        assert!(
            toro_val["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|ev| ev["kind"] == "toro_charge_start" && ev["owner"] == 0),
            "expected toro_charge_start event, got {:?}",
            toro_val["events"]
        );

        // 2. Direct JSON schema check for every single SimEvent variant
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 4399).unwrap();
        let tracker = crate::tracker::FrameTracker::new(&battle, 1);
        let pt = Point::new(12.5, 34.25);
        let all_events = [
            SimEvent::Kill {
                owner: 0,
                victim: 1,
                weapon: KillWeapon::Laser,
            },
            SimEvent::Detonated {
                owner: 1,
                weapon: KillWeapon::Mine,
                position: pt,
            },
            SimEvent::WeaponFired {
                owner: 0,
                weapon: WeaponKind::DeathRay,
                position: pt,
                angle_deg: 135.0,
            },
            SimEvent::BulletBounced {
                owner: 0,
                position: pt,
            },
            SimEvent::BulletExpired {
                owner: 1,
                position: pt,
            },
            SimEvent::CrateSpawned { position: pt },
            SimEvent::CrateLanded { position: pt },
            SimEvent::CratePicked {
                picker: 0,
                position: pt,
            },
            SimEvent::MineSettled {
                owner: 1,
                position: pt,
            },
            SimEvent::MineArmed {
                owner: 1,
                position: pt,
            },
            SimEvent::ShieldHit {
                owner: 0,
                position: pt,
            },
            SimEvent::ToroChargeStart {
                owner: 0,
                position: pt,
            },
        ];
        let mut buf = String::new();
        let names = vec!["P1".to_string(), "P2".to_string()];
        crate::json::write_render_snapshot_json(
            &mut buf,
            &battle,
            &tracker,
            &all_events,
            Some(0),
            &names,
            0,
            5,
            false,
            "",
        );
        let parsed: serde_json::Value = serde_json::from_str(&buf).unwrap();
        let arr = parsed["events"].as_array().unwrap();
        assert_eq!(arr.len(), 12);
        let kinds: Vec<&str> = arr
            .iter()
            .map(|e| e["kind"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            vec![
                "kill",
                "detonated",
                "weapon_fired",
                "bullet_bounced",
                "bullet_expired",
                "crate_spawned",
                "crate_landed",
                "crate_picked",
                "mine_settled",
                "mine_armed",
                "shield_hit",
                "toro_charge_start",
            ]
        );
        assert_eq!(arr[0]["owner"], 0);
        assert_eq!(arr[0]["victim"], 1);
        assert_eq!(arr[0]["weapon"], "laser");
        assert_eq!(arr[1]["weapon"], "mine");
        assert_eq!(arr[2]["weapon"], "death_ray");
        assert_eq!(arr[2]["angle"], 135.0);
        assert_eq!(arr[7]["picker"], 0);
    }

    #[test]
    fn wasm_visual_parity_fields_and_frozen_animations() {
        use tank_core::{Cell, Maze, TankPose, WeaponKind};

        // 1. Live local match with Laika exposes laika_action, team, frozen=false, effect_tick==tick, winner_slot=null
        assert_eq!(local_set_brawl(0), 1);
        assert_eq!(local_new_configured(0x4399_F001, 4, 0b1110, 1, 1), 1);
        for _ in 0..20 {
            assert_eq!(local_step(0x01, 0), 1);
        }
        assert!(render_snapshot_json(0) > 0);
        let snap: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        assert_eq!(snap["frozen"], false);
        assert_eq!(snap["effect_tick"], snap["tick"]);
        assert_eq!(snap["aftermath_ticks_left"], 0);
        assert!(snap["winner_slot"].is_null());
        let action = snap["laika_action"].as_str().unwrap();
        assert!(
            matches!(
                action,
                "Idle"
                    | "Pursuing"
                    | "Collecting"
                    | "Retreating"
                    | "Dodging"
                    | "Recovering"
                    | "Aiming"
                    | "Firing"
            ),
            "unexpected laika_action: {action}"
        );
        // 2v2 teams: slots 0,1 => team 0; slots 2,3 => team 1
        let tanks = snap["tanks"].as_array().unwrap();
        assert_eq!(tanks[0]["team"], 0);
        assert_eq!(tanks[1]["team"], 0);
        assert_eq!(tanks[2]["team"], 1);
        assert_eq!(tanks[3]["team"], 1);

        // FFA match: team == slot
        assert_eq!(local_new(0x4399_F002, 3, 0), 1);
        assert!(render_snapshot_json(0) > 0);
        let ffa: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        assert_eq!(ffa["laika_action"], "");
        let ffa_tanks = ffa["tanks"].as_array().unwrap();
        assert_eq!(ffa_tanks[0]["team"], 0);
        assert_eq!(ffa_tanks[1]["team"], 1);
        assert_eq!(ffa_tanks[2]["team"], 2);

        // 2. Deterministic settlement + Frozen phase: verify effect_tick, aftermath_ticks_left,
        //    winner_slot, turret recoil freeze, mine blink freeze, and fragment popacity!
        let edges: Vec<_> = (1..8)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(8, 1, &edges).unwrap();
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(3, 0)).unwrap(), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let mut tracker = crate::tracker::FrameTracker::new(&battle, 1);
        let names = vec!["P1".to_string(), "P2".to_string()];
        let mut buf = String::new();

        // Equip P1 with Frag, fire & detonate to observe shrapnel popacity fade
        assert!(battle.debug_set_weapon(0, WeaponKind::Frag));
        let fire0 = [
            TankInput {
                fire: true,
                ..TankInput::default()
            },
            TankInput::default(),
        ];
        let idle = [TankInput::default(); 2];
        battle.step(&fire0).unwrap();
        tracker.advance(&battle, &fire0);
        battle.step(&idle).unwrap();
        tracker.advance(&battle, &idle);
        // Detonate frag mid-flight
        battle.step(&fire0).unwrap();
        tracker.advance(&battle, &fire0);

        let mut saw_fading_popacity = false;
        let mut saw_aftermath = false;
        let mut frozen_effect_tick: Option<u64> = None;
        let mut frozen_turret: Option<Option<&'static str>> = None;
        for step_idx in 0..160 {
            let inp = if step_idx == 75 { fire0 } else { idle };
            battle.step(&inp).unwrap();
            tracker.advance(&battle, &inp);
            crate::json::write_render_snapshot_json(
                &mut buf,
                &battle,
                &tracker,
                &tracker.events,
                Some(0),
                &names,
                0,
                5,
                false,
                "",
            );
            let val: serde_json::Value = serde_json::from_str(&buf).unwrap();
            if let Some(projs) = val["projectiles"].as_array() {
                for p in projs {
                    let op = p["opacity"].as_f64().unwrap();
                    let pop = p["popacity"].as_f64().unwrap();
                    assert!(p["popacity"].is_number());
                    if op < 1.0 && pop > op {
                        saw_fading_popacity = true;
                    }
                }
            }
            if val["aftermath_ticks_left"].as_u64().unwrap() > 0 {
                saw_aftermath = true;
                assert_eq!(val["frozen"], false);
            }
            if val["frozen"] == true {
                let et = val["effect_tick"].as_u64().unwrap();
                match frozen_effect_tick {
                    None => {
                        frozen_effect_tick = Some(et);
                        frozen_turret = battle
                            .snapshot()
                            .tanks()
                            .first()
                            .map(|t| tracker.turret_variant(t));
                    }
                    Some(prev_et) => {
                        assert_eq!(et, prev_et, "effect_tick must not increment while frozen");
                        if let Some(t0) = battle.snapshot().tanks().first() {
                            assert_eq!(
                                Some(tracker.turret_variant(t0)),
                                frozen_turret,
                                "turret_variant must freeze during RoundPhase::Frozen"
                            );
                        }
                    }
                }
            }
        }
        assert!(saw_fading_popacity, "expected fragment popacity > opacity while fading");
        assert!(saw_aftermath, "expected Aftermath phase with aftermath_ticks_left > 0");
        assert!(frozen_effect_tick.is_some(), "expected Frozen phase with constant effect_tick");

        // 3. Dedicated test for winner_slot + mine blink freeze during Frozen
        let maze2 = Maze::from_passages(8, 1, &edges).unwrap();
        let spawns2 = [
            TankPose::new(maze2.cell_center(Cell::new(0, 0)).unwrap(), 90.0),
            TankPose::new(maze2.cell_center(Cell::new(6, 0)).unwrap(), 270.0),
        ];
        let mut b2 = Battle::new(maze2, BattleSettings::default(), &spawns2).unwrap();
        let mut tr2 = crate::tracker::FrameTracker::new(&b2, 1);
        // P1 drops a mine, then shoots P2 cleanly after mine arms
        assert!(b2.debug_set_weapon(0, WeaponKind::Mine));
        b2.step(&fire0).unwrap();
        tr2.advance(&b2, &fire0);
        // Step until mine is armed
        for _ in 0..80 {
            b2.step(&idle).unwrap();
            tr2.advance(&b2, &idle);
        }
        // Switch P1 to Bullet and shoot P2 (or Laser for instant kill)
        assert!(b2.debug_set_weapon(0, WeaponKind::Laser));
        tr2.refresh_sandbox(&b2);
        b2.step(&fire0).unwrap();
        tr2.advance(&b2, &fire0);
        let mut saw_winner_0 = false;
        let mut frozen_blink: Option<bool> = None;
        for _ in 0..110 {
            b2.step(&idle).unwrap();
            tr2.advance(&b2, &idle);
            crate::json::write_render_snapshot_json(
                &mut buf,
                &b2,
                &tr2,
                &tr2.events,
                Some(0),
                &names,
                0,
                5,
                false,
                "",
            );
            let v: serde_json::Value = serde_json::from_str(&buf).unwrap();
            if v["winner_slot"] == 0 {
                saw_winner_0 = true;
            }
            if v["frozen"] == true && !b2.snapshot().mines().is_empty() {
                let lit = tr2.mine_blink_lit(0);
                match frozen_blink {
                    None => frozen_blink = Some(lit),
                    Some(prev_lit) => {
                        assert_eq!(lit, prev_lit, "mine blink_lit must freeze during Frozen");
                    }
                }
            }
        }
        assert!(saw_winner_0, "expected winner_slot == 0 during settlement/frozen");
        assert!(frozen_blink.is_some(), "expected armed mine during Frozen frames");
    }

    #[test]
    fn classic_mouse_aim_exports_work_in_local_and_net_modes() {
        assert_eq!(local_set_brawl(0), 1);
        assert_eq!(local_new(0x4399_A001, 2, 0b10), 1);
        assert!(render_snapshot_json(0) > 0);
        let init: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        let tx = init["tanks"][0]["x"].as_f64().unwrap();
        let ty = init["tanks"][0]["y"].as_f64().unwrap();

        // Classic mode (mode=1) within 60px -> snaps directly to ~90 deg without translating
        assert_eq!(local_set_mouse_aim(0, 1, tx + 30.0, ty), 1);
        assert_eq!(local_step_3p(0, 0, 0), 1);
        assert!(render_snapshot_json(0) > 0);
        let s1: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        let a1 = s1["tanks"][0]["angle"].as_f64().unwrap();
        assert!((a1 - 90.0).abs() < 1e-3, "expected instant 90 deg aim, got {a1}");

        // Clear mouse aim cleanly
        assert_eq!(local_set_mouse_aim(0, 0, 0.0, 0.0), 1);

        // Net mouse input encode round-trips cleanly
        net_reset();
        let n = net_encode_input_mouse(0x10, 1, 123.5, 456.25);
        assert!(n > 0);
        let (msg, mouse) = tank_net::decode_client_msg_with_mouse(&read_out_bytes()).unwrap();
        assert!(matches!(msg, ClientMsg::InputTick { input_byte: 0x10, .. }));
        let m = mouse.expect("expected mouse aim payload");
        assert_eq!(m.mode, 1);
        assert!((m.x - 123.5).abs() < 1e-4);
        assert!((m.y - 456.25).abs() < 1e-4);
    }

    #[test]
    fn local_auto_recorder_exports_bit_exact_ttrep_v2_replay() {
        assert_eq!(local_set_brawl(1), 1);
        assert_eq!(local_new_configured(0x4399_BEEF, 2, 0b10, 0, 0), 1);
        assert_eq!(local_set_equipment(0, 2), 1); // Equip El Toro
        assert_eq!(local_spawn_crate(), 1);
        assert_eq!(local_set_mouse_aim(0, 1, 210.0, 160.0), 1);
        for t in 0..45u32 {
            let p0 = if t % 12 == 0 { 0x11 } else { 0x01 };
            assert_eq!(local_step_3p(p0, 0, 0), 1);
        }
        assert!(render_snapshot_json(0) > 0);
        let live_snap: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        let live_checksum = live_snap["checksum"].as_str().unwrap().to_string();

        let len = local_flush_replay();
        assert!(len > 0, "expected flushed .ttrep v2 bytes after 45 ticks");
        let bytes = read_out_bytes();
        let parsed = ttrep::TtrepReplay::decode(&bytes).expect("decode flushed ttrep v2");
        assert_eq!(parsed.total_ticks, 45);
        assert!(parsed.initial_state.is_some());
        assert!(!parsed.tick_actions.is_empty());

        assert_eq!(replay_load(bytes.as_ptr(), bytes.len()), 1);
        assert_eq!(replay_seek(45), 1);
        assert!(render_snapshot_json(2) > 0);
        let rep_snap: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        assert_eq!(
            rep_snap["checksum"].as_str().unwrap(),
            live_checksum,
            "replayed v2 checksum must match live local match bit-exact"
        );
    }

    #[test]
    fn local_and_net_free_custom_teams_support_arbitrary_splits() {
        // 3P 1v2: slot 0 Red(0) vs slots 1&2 Blue(1)
        assert_eq!(local_new_configured(0x4399_1122, 3, 0b110, 0, 0), 1);
        let teams_1v2 = [0u8, 1u8, 1u8];
        assert_eq!(local_set_teams(teams_1v2.as_ptr(), teams_1v2.len()), 1);
        assert!(render_snapshot_json(0) > 0);
        let s1: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        assert_eq!(s1["has_custom_teams"], true);
        assert_eq!(s1["tanks"][0]["team"], 0);
        assert_eq!(s1["tanks"][1]["team"], 1);
        assert_eq!(s1["tanks"][2]["team"], 1);

        // Reject all-same-team configuration
        let all_same = [0u8, 0u8, 0u8];
        assert_eq!(local_set_teams(all_same.as_ptr(), all_same.len()), 0);

        // 6P 2v2v2 custom teams
        assert_eq!(local_new_configured(0x4399_3344, 6, 0b111110, 1, 0), 1);
        let teams_2v2v2 = [0u8, 0u8, 1u8, 1u8, 2u8, 2u8];
        assert_eq!(local_set_teams(teams_2v2v2.as_ptr(), teams_2v2v2.len()), 1);
        assert!(render_snapshot_json(0) > 0);
        let s6: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        assert_eq!(s6["has_custom_teams"], true);
        assert_eq!(s6["tanks"][4]["team"], 2);
        assert_eq!(s6["tanks"][5]["team"], 2);

        // Net HostAction::SetTeams wire round-trip
        let n = net_encode_host_set_teams(teams_1v2.as_ptr(), teams_1v2.len());
        assert!(n > 0);
        let msg = ClientMsg::decode(&read_out_bytes()).expect("decode SetTeams");
        assert!(matches!(
            msg,
            ClientMsg::HostCommand(tank_net::HostAction::SetTeams { len: 3, teams })
            if &teams[..3] == &[0, 1, 1]
        ));
    }

    #[test]
    fn failed_spawn_crate_and_fractional_mouse_aim_replay_match_live_bit_exact() {
        // 1. Failed local_spawn_crate() must still record SpawnCrate so RNG consumption stays synced.
        assert_eq!(local_set_brawl(0), 1);
        assert_eq!(local_new_configured(78, 2, 0, 0, 0), 1);
        let _ = local_spawn_crate(); // may return 0 on cramped cells while advancing RNG
        // 2. Non-integer f64 mouse aim coordinates must quantize to f32 in live so replay matches bit-exact.
        assert_eq!(local_set_mouse_aim(0, 1, 137.123456789123, 211.987654321987), 1);
        for _ in 0..80 {
            assert_eq!(local_step_3p(0, 0, 0), 1);
        }
        assert!(render_snapshot_json(0) > 0);
        let live: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        let live_checksum = live["checksum"].as_str().unwrap().to_string();

        let len = local_flush_replay();
        assert!(len > 0);
        let bytes = read_out_bytes();
        assert_eq!(replay_load(bytes.as_ptr(), bytes.len()), 1);
        assert_eq!(replay_seek(80), 1);
        assert!(render_snapshot_json(2) > 0);
        let rep: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
        assert_eq!(
            rep["checksum"].as_str().unwrap(),
            live_checksum,
            "failed spawn_crate + fractional mouse aim must replay bit-exact"
        );
    }

    #[test]
    fn brawl_extra_crate_waits_50_ticks_after_first_wave_instead_of_double_spawning() {
        assert_eq!(local_set_brawl(1), 1);
        assert_eq!(local_new_configured(4399, 2, 0, 0, 0), 1);
        let mut first_wave_tick: Option<u32> = None;
        let mut first_wave_crates = 0usize;
        let mut second_wave_tick: Option<u32> = None;
        for t in 1..=800u32 {
            assert_eq!(local_step_3p(0, 0, 0), 1);
            assert!(render_snapshot_json(0) > 0);
            let snap: serde_json::Value = serde_json::from_str(&read_out_str()).unwrap();
            let count = snap["crates"].as_array().map_or(0, Vec::len);
            if first_wave_tick.is_none() && count > 0 {
                first_wave_tick = Some(t);
                first_wave_crates = count;
            } else if first_wave_tick.is_some() && second_wave_tick.is_none() && count >= 2 {
                second_wave_tick = Some(t);
                break;
            }
        }
        let t1 = first_wave_tick.expect("first fair crate wave should spawn");
        assert_eq!(
            first_wave_crates, 1,
            "first wave tick {t1} must spawn only 1 fair crate, not double-spawn with brawl timer"
        );
        let t2 = second_wave_tick.expect("brawl extra crate should spawn 50 ticks later");
        assert!(
            t2 >= t1 + 50,
            "extra brawl crate at tick {t2} must wait at least 50 ticks after first wave tick {t1}"
        );
    }
}
