use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tank_core::{Battle, CustomMapSpec, EquipmentSnapshot, TankInput, WeaponKind};
use tank_net::{
    decode_input_byte, decode_server_msg_with_custom_map, encode_input_byte, ClientMsg,
    CustomMapWire, HostAction, MatchStartInfo, RoomConfig, SeatRole, ServerMsg,
};
use tank_server::{spawn_server, Room, ServerConfig};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct TestClient {
    ws: WsStream,
}

impl TestClient {
    async fn connect(url: &str) -> Self {
        let (ws, _) = timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(url))
            .await
            .expect("ws connect timed out")
            .expect("ws connect failed");
        Self { ws }
    }

    async fn send(&mut self, msg: &ClientMsg) {
        self.ws
            .send(Message::Binary(msg.encode()))
            .await
            .expect("ws send failed");
    }

    async fn send_raw_binary(&mut self, bytes: Vec<u8>) {
        self.ws
            .send(Message::Binary(bytes))
            .await
            .expect("ws raw send failed");
    }

    async fn recv_raw_binary(&mut self) -> Vec<u8> {
        let deadline = Duration::from_secs(5);
        loop {
            let frame = timeout(deadline, self.ws.next())
                .await
                .expect("ws recv timed out")
                .expect("ws stream ended unexpectedly")
                .expect("ws recv error");
            match frame {
                Message::Binary(bytes) => return bytes,
                Message::Ping(_) | Message::Pong(_) => continue,
                other => panic!("unexpected ws message: {other:?}"),
            }
        }
    }

    async fn recv(&mut self) -> ServerMsg {
        let bytes = self.recv_raw_binary().await;
        ServerMsg::decode(&bytes).expect("server sent invalid ServerMsg")
    }

    async fn close(mut self) {
        let _ = self.ws.close(None).await;
    }
}

fn step_local(battle: &mut Battle, input_bytes: &[u8]) -> u64 {
    let inputs: Vec<TankInput> = input_bytes.iter().copied().map(decode_input_byte).collect();
    let mut hits = Vec::new();
    battle
        .step_into(&inputs, &mut hits)
        .expect("local battle step failed")
}

#[tokio::test]
async fn two_clients_plus_laika_deterministic_checksum_sync() {
    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 8,
        tick_hz: 25,
        web_dir: None,
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server");
    let url = server.ws_url();

    let mut client_a = TestClient::connect(&url).await;
    let mut client_b = TestClient::connect(&url).await;

    // Bad binary frame returns Error(400) without closing the connection.
    client_a.send_raw_binary(b"BAD!".to_vec()).await;
    match client_a.recv().await {
        ServerMsg::Error { code, .. } => assert_eq!(code, 400),
        other => panic!("expected Error(400) for bad frame, got {other:?}"),
    }

    // Client A joins room -> slot 0, host.
    client_a
        .send(&ClientMsg::JoinRoom {
            room_id: "sync-room".to_string(),
            player_name: "Alice".to_string(),
            role: SeatRole::Human,
            reconnect_token: None,
        })
        .await;
    match client_a.recv().await {
        ServerMsg::Welcome {
            your_slot,
            is_host,
            room_id,
            ..
        } => {
            assert_eq!(your_slot, Some(0));
            assert!(is_host);
            assert_eq!(room_id, "sync-room");
        }
        other => panic!("expected Welcome for A, got {other:?}"),
    }

    // Client B joins same room -> slot 1, non-host.
    client_b
        .send(&ClientMsg::JoinRoom {
            room_id: "sync-room".to_string(),
            player_name: "Bob".to_string(),
            role: SeatRole::Human,
            reconnect_token: None,
        })
        .await;
    match client_b.recv().await {
        ServerMsg::Welcome {
            your_slot, is_host, ..
        } => {
            assert_eq!(your_slot, Some(1));
            assert!(!is_host);
        }
        other => panic!("expected Welcome for B, got {other:?}"),
    }

    // Non-host HostCommand must return Error(403).
    client_b
        .send(&ClientMsg::HostCommand(HostAction::AddLaika))
        .await;
    loop {
        match client_b.recv().await {
            ServerMsg::Error { code, .. } => {
                assert_eq!(code, 403);
                break;
            }
            ServerMsg::LobbyUpdate { .. } => continue,
            other => panic!("expected Error(403) for non-host, got {other:?}"),
        }
    }

    // Host updates config (with out-of-range values to verify clamping), sets ready, adds Laika, starts match.
    client_a
        .send(&ClientMsg::HostCommand(HostAction::SetConfig(RoomConfig {
            max_tanks: 99,
            max_bullets: 99,
            use_smooth_collision: true,
            crate_max: 99,
            crate_interval_mult: 1.0,
            brawl_mode: false,
            large_maze: false,
            team_2v2: false,
        })))
        .await;
    client_a.send(&ClientMsg::SetReady { ready: true }).await;
    client_b.send(&ClientMsg::SetReady { ready: true }).await;
    client_a
        .send(&ClientMsg::HostCommand(HostAction::AddLaika))
        .await;
    client_a
        .send(&ClientMsg::HostCommand(HostAction::StartMatch {
            seed: Some(4399),
        }))
        .await;

    let mut start_a: Option<MatchStartInfo> = None;
    let mut start_b: Option<MatchStartInfo> = None;
    let mut saw_clamped_config = false;
    while start_a.is_none() {
        match client_a.recv().await {
            ServerMsg::LobbyUpdate { config, .. } => {
                if config.max_tanks == 8 && config.max_bullets == 10 && config.crate_max == 10 {
                    saw_clamped_config = true;
                }
            }
            ServerMsg::MatchStart(info) => start_a = Some(info),
            other => panic!("unexpected msg for A before MatchStart: {other:?}"),
        }
    }
    assert!(saw_clamped_config, "SetConfig clamping should be observed");

    while start_b.is_none() {
        match client_b.recv().await {
            ServerMsg::LobbyUpdate { .. } => continue,
            ServerMsg::MatchStart(info) => start_b = Some(info),
            other => panic!("unexpected msg for B before MatchStart: {other:?}"),
        }
    }

    let info_a = start_a.unwrap();
    let info_b = start_b.unwrap();
    assert_eq!(info_a.seed, 4399);
    assert_eq!(info_a.tank_count, 3);
    assert_eq!(info_a.your_slot, Some(0));
    assert_eq!(info_b.your_slot, Some(1));
    assert_eq!(info_a.seat_names[2], "Laika-1");

    // Ping/Pong check during active match.
    client_a
        .send(&ClientMsg::Ping {
            client_time_ms: 987_654,
        })
        .await;

    let mut battle_a = Battle::new_random_round_with_options(
        usize::from(info_a.tank_count),
        info_a.options,
        info_a.fixed_maze,
        info_a.seed,
    )
    .expect("init battle A");
    let mut battle_b = Battle::new_random_round_with_options(
        usize::from(info_b.tank_count),
        info_b.options,
        info_b.fixed_maze,
        info_b.seed,
    )
    .expect("init battle B");

    let mut saw_pong = false;
    let mut verified_tick25_a = false;
    let mut verified_tick25_b = false;

    let mut tick_a = 0u64;
    let mut tick_b = 0u64;
    while tick_a < 30 || tick_b < 30 {
        if tick_a <= tick_b && tick_a < 30 {
            let inp_a = encode_input_byte(TankInput {
                forward: tick_a % 3 != 0,
                backward: false,
                left: tick_a % 5 == 0,
                right: false,
                fire: tick_a == 4 || tick_a == 12,
            });
            client_a
                .send(&ClientMsg::InputTick {
                    tick: tick_a,
                    input_byte: inp_a,
                    client_checksum: None,
                })
                .await;

            match client_a.recv().await {
                ServerMsg::Pong { client_time_ms, .. } => {
                    assert_eq!(client_time_ms, 987_654);
                    saw_pong = true;
                }
                ServerMsg::TickBroadcast(frame) => {
                    assert_eq!(frame.inputs.len(), 3);
                    let stepped = step_local(&mut battle_a, &frame.inputs);
                    assert_eq!(stepped, frame.tick);
                    tick_a = frame.tick;
                    if frame.tick == 25 {
                        assert_eq!(
                            frame.server_checksum,
                            Some(battle_a.state_checksum()),
                            "Client A tick-25 checksum must match server bit-exact"
                        );
                        verified_tick25_a = true;
                    }
                }
                ServerMsg::LobbyUpdate { .. } => {}
                other => panic!("unexpected msg for A during match: {other:?}"),
            }
        } else {
            let inp_b = encode_input_byte(TankInput {
                forward: tick_b % 2 == 0,
                backward: false,
                left: false,
                right: tick_b % 4 == 0,
                fire: tick_b == 7,
            });
            client_b
                .send(&ClientMsg::InputTick {
                    tick: tick_b,
                    input_byte: inp_b,
                    client_checksum: None,
                })
                .await;

            match client_b.recv().await {
                ServerMsg::TickBroadcast(frame) => {
                    assert_eq!(frame.inputs.len(), 3);
                    let stepped = step_local(&mut battle_b, &frame.inputs);
                    assert_eq!(stepped, frame.tick);
                    tick_b = frame.tick;
                    if frame.tick == 25 {
                        assert_eq!(
                            frame.server_checksum,
                            Some(battle_b.state_checksum()),
                            "Client B tick-25 checksum must match server bit-exact"
                        );
                        verified_tick25_b = true;
                    }
                }
                ServerMsg::LobbyUpdate { .. } => {}
                other => panic!("unexpected msg for B during match: {other:?}"),
            }
        }
    }

    assert!(saw_pong, "must receive Pong for Ping");
    assert!(verified_tick25_a, "Client A must verify tick-25 checksum");
    assert!(verified_tick25_b, "Client B must verify tick-25 checksum");
    assert_eq!(battle_a.state_checksum(), battle_b.state_checksum());

    client_a.close().await;
    client_b.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn disconnect_and_reconnect_reclaims_exact_original_seat_and_syncs_state() {
    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 8,
        tick_hz: 25,
        web_dir: None,
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server");
    let url = server.ws_url();

    let mut client_a = TestClient::connect(&url).await;
    let mut client_b = TestClient::connect(&url).await;

    // Client A joins slot 0 and saves its reconnect_token.
    client_a
        .send(&ClientMsg::JoinRoom {
            room_id: "reclaim-room".to_string(),
            player_name: "ReclaimA".to_string(),
            role: SeatRole::Human,
            reconnect_token: None,
        })
        .await;
    let token_a = match client_a.recv().await {
        ServerMsg::Welcome {
            your_slot,
            reconnect_token,
            is_host,
            ..
        } => {
            assert_eq!(your_slot, Some(0));
            assert!(is_host);
            assert_ne!(reconnect_token, 0);
            reconnect_token
        }
        other => panic!("expected Welcome for A, got {other:?}"),
    };

    // Client B joins slot 1.
    client_b
        .send(&ClientMsg::JoinRoom {
            room_id: "reclaim-room".to_string(),
            player_name: "SteadyB".to_string(),
            role: SeatRole::Human,
            reconnect_token: None,
        })
        .await;
    match client_b.recv().await {
        ServerMsg::Welcome { your_slot, .. } => assert_eq!(your_slot, Some(1)),
        other => panic!("expected Welcome for B, got {other:?}"),
    }

    // Start match.
    client_a
        .send(&ClientMsg::HostCommand(HostAction::StartMatch {
            seed: Some(2026),
        }))
        .await;

    let info_a = loop {
        match client_a.recv().await {
            ServerMsg::MatchStart(info) => break info,
            ServerMsg::LobbyUpdate { .. } => continue,
            other => panic!("unexpected msg for A: {other:?}"),
        }
    };
    let info_b = loop {
        match client_b.recv().await {
            ServerMsg::MatchStart(info) => break info,
            ServerMsg::LobbyUpdate { .. } => continue,
            other => panic!("unexpected msg for B: {other:?}"),
        }
    };

    let mut battle_a = Battle::new_random_round_with_options(
        usize::from(info_a.tank_count),
        info_a.options,
        info_a.fixed_maze,
        info_a.seed,
    )
    .expect("battle A");
    let mut battle_b = Battle::new_random_round_with_options(
        usize::from(info_b.tank_count),
        info_b.options,
        info_b.fixed_maze,
        info_b.seed,
    )
    .expect("battle B");

    // Step 15 live ticks with both A and B connected.
    let drive_a = encode_input_byte(TankInput {
        forward: true,
        backward: false,
        left: true,
        right: false,
        fire: false,
    });
    client_a
        .send(&ClientMsg::InputTick {
            tick: 0,
            input_byte: drive_a,
            client_checksum: None,
        })
        .await;

    while battle_a.tick() < 15 || battle_b.tick() < 15 {
        if battle_a.tick() < 15 {
            if let ServerMsg::TickBroadcast(frame) = client_a.recv().await {
                assert_eq!(step_local(&mut battle_a, &frame.inputs), frame.tick);
            }
        }
        if battle_b.tick() < 15 {
            if let ServerMsg::TickBroadcast(frame) = client_b.recv().await {
                assert_eq!(step_local(&mut battle_b, &frame.inputs), frame.tick);
            }
        }
    }

    // Client A disconnects at tick 15!
    client_a.close().await;

    // Server continues 10 ticks (to tick 25); Client B observes LobbyUpdate with seat 0 disconnected + host transfer.
    let mut saw_disconnect_update = false;
    let mut saw_neutral_slot0 = false;
    let mut tick25_checksum = None;
    while battle_b.tick() < 25 {
        match client_b.recv().await {
            ServerMsg::LobbyUpdate {
                host_slot, seats, ..
            } => {
                if seats[0].occupied && !seats[0].connected {
                    saw_disconnect_update = true;
                    assert_eq!(host_slot, Some(1), "host must transfer cleanly to Client B");
                }
            }
            ServerMsg::TickBroadcast(frame) => {
                if saw_disconnect_update {
                    assert_eq!(
                        frame.inputs[0], 0,
                        "disconnected slot 0 must hold neutral input 0"
                    );
                    saw_neutral_slot0 = true;
                }
                assert_eq!(step_local(&mut battle_b, &frame.inputs), frame.tick);
                if frame.tick == 25 {
                    assert_eq!(frame.server_checksum, Some(battle_b.state_checksum()));
                    tick25_checksum = frame.server_checksum;
                }
            }
            other => panic!("unexpected msg for B while A disconnected: {other:?}"),
        }
    }
    assert!(saw_disconnect_update, "must observe seat 0 disconnect");
    assert!(saw_neutral_slot0, "must observe neutral input for disconnected seat 0");
    assert!(tick25_checksum.is_some());

    // Client A reconnects with original reconnect_token and reclaims exact slot 0!
    let mut client_a_re = TestClient::connect(&url).await;
    client_a_re
        .send(&ClientMsg::JoinRoom {
            room_id: "reclaim-room".to_string(),
            player_name: "ReclaimA".to_string(),
            role: SeatRole::Human,
            reconnect_token: Some(token_a),
        })
        .await;

    // Expect Welcome -> MatchStart -> StateSnapshot in exact order.
    match client_a_re.recv().await {
        ServerMsg::Welcome {
            your_slot,
            reconnect_token,
            seats,
            ..
        } => {
            assert_eq!(your_slot, Some(0), "must reclaim exact original slot 0");
            assert_eq!(reconnect_token, token_a);
            assert!(seats[0].occupied && seats[0].connected);
        }
        other => panic!("expected Welcome on reconnect, got {other:?}"),
    }

    match client_a_re.recv().await {
        ServerMsg::MatchStart(info) => {
            assert_eq!(info.your_slot, Some(0), "MatchStart must carry reclaimed slot 0");
            assert_eq!(info.seed, 2026);
        }
        other => panic!("expected MatchStart on reconnect, got {other:?}"),
    }

    let (snap_tick, snap_bytes) = match client_a_re.recv().await {
        ServerMsg::StateSnapshot { tick, state_bytes } => (tick, state_bytes),
        other => panic!("expected StateSnapshot on reconnect, got {other:?}"),
    };
    let mut battle_a_re =
        Battle::from_state_bytes(&snap_bytes).expect("decode reconnect StateSnapshot");
    assert_eq!(battle_a_re.tick(), snap_tick);
    assert!(
        snap_tick >= 25 && snap_tick <= 30,
        "reconnect snapshot tick {snap_tick} should leave >= 20 ticks before tick 50"
    );

    // Client A immediately resumes sending input commands; verify they take effect and tick-50 checksum matches bit-exact!
    let resumed_input = encode_input_byte(TankInput {
        forward: true,
        backward: false,
        left: false,
        right: true,
        fire: true,
    });
    client_a_re
        .send(&ClientMsg::InputTick {
            tick: snap_tick,
            input_byte: resumed_input,
            client_checksum: None,
        })
        .await;

    let mut saw_resumed_input = false;
    let mut tick50_a = None;
    let mut tick50_b = None;

    while battle_a_re.tick() < 50 || battle_b.tick() < 50 {
        if battle_a_re.tick() < 50 {
            match client_a_re.recv().await {
                ServerMsg::TickBroadcast(frame) => {
                    if frame.tick > battle_a_re.tick() {
                        if frame.inputs[0] == resumed_input {
                            saw_resumed_input = true;
                        }
                        assert_eq!(step_local(&mut battle_a_re, &frame.inputs), frame.tick);
                        if frame.tick == 50 {
                            assert_eq!(
                                frame.server_checksum,
                                Some(battle_a_re.state_checksum()),
                                "reconnected Client A must match tick-50 checksum bit-exact"
                            );
                            tick50_a = frame.server_checksum;
                        }
                    }
                }
                ServerMsg::LobbyUpdate { .. } => {}
                other => panic!("unexpected msg for reconnected A: {other:?}"),
            }
        }
        if battle_b.tick() < 50 {
            match client_b.recv().await {
                ServerMsg::TickBroadcast(frame) => {
                    assert_eq!(step_local(&mut battle_b, &frame.inputs), frame.tick);
                    if frame.tick == 50 {
                        assert_eq!(
                            frame.server_checksum,
                            Some(battle_b.state_checksum()),
                            "Client B must match tick-50 checksum bit-exact"
                        );
                        tick50_b = frame.server_checksum;
                    }
                }
                ServerMsg::LobbyUpdate { .. } => {}
                other => panic!("unexpected msg for B: {other:?}"),
            }
        }
    }

    assert!(
        saw_resumed_input,
        "reconnected Client A input commands must resume immediately"
    );
    assert!(tick50_a.is_some());
    assert_eq!(tick50_a, tick50_b);
    assert_eq!(battle_a_re.state_checksum(), battle_b.state_checksum());

    client_a_re.close().await;
    client_b.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn desync_self_healing_and_late_join_spectator_snapshot() {
    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 8,
        tick_hz: 25,
        web_dir: None,
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server");
    let url = server.ws_url();

    let mut host = TestClient::connect(&url).await;
    host.send(&ClientMsg::JoinRoom {
        room_id: "heal-room".to_string(),
        player_name: "SoloHost".to_string(),
        role: SeatRole::Human,
        reconnect_token: None,
    })
    .await;
    match host.recv().await {
        ServerMsg::Welcome {
            your_slot, is_host, ..
        } => {
            assert_eq!(your_slot, Some(0));
            assert!(is_host);
        }
        other => panic!("expected Welcome, got {other:?}"),
    }

    // Solo host starts match -> server must auto-add 1 ServerLaika so tank_count == 2!
    host.send(&ClientMsg::HostCommand(HostAction::StartMatch {
        seed: Some(777),
    }))
    .await;

    let start_info = loop {
        match host.recv().await {
            ServerMsg::MatchStart(info) => break info,
            ServerMsg::LobbyUpdate { .. } => continue,
            other => panic!("expected MatchStart, got {other:?}"),
        }
    };
    assert_eq!(start_info.tank_count, 2, "solo StartMatch must auto-add 1 ServerLaika");
    assert_eq!(start_info.seat_names[1], "Laika-1");

    // Advance 5 live ticks.
    let mut host_tick = 0u64;
    while host_tick < 5 {
        if let ServerMsg::TickBroadcast(frame) = host.recv().await {
            host_tick = frame.tick;
        }
    }

    // Send deliberately wrong client_checksum for tick 5 -> triggers immediate StateSnapshot!
    host.send(&ClientMsg::InputTick {
        tick: 5,
        input_byte: 1,
        client_checksum: Some(0xDEAD_BEEF_CAFE_BABE),
    })
    .await;

    let mut healed_snap = None;
    for _ in 0..10 {
        match host.recv().await {
            ServerMsg::StateSnapshot { tick, state_bytes } => {
                let decoded =
                    Battle::from_state_bytes(&state_bytes).expect("decode self-heal snapshot");
                assert_eq!(decoded.tick(), tick);
                assert!(tick >= 5);
                healed_snap = Some(decoded);
                break;
            }
            ServerMsg::TickBroadcast(_) => continue,
            other => panic!("unexpected msg waiting for self-heal snapshot: {other:?}"),
        }
    }
    assert!(healed_snap.is_some(), "bad client_checksum must trigger auto StateSnapshot");

    // Explicit RequestSnapshot also works.
    host.send(&ClientMsg::RequestSnapshot { from_tick: 0 }).await;
    let mut requested_snap = false;
    for _ in 0..10 {
        match host.recv().await {
            ServerMsg::StateSnapshot { tick, state_bytes } => {
                let decoded =
                    Battle::from_state_bytes(&state_bytes).expect("decode requested snapshot");
                assert_eq!(decoded.tick(), tick);
                requested_snap = true;
                break;
            }
            ServerMsg::TickBroadcast(_) => continue,
            other => panic!("unexpected msg waiting for requested snapshot: {other:?}"),
        }
    }
    assert!(requested_snap, "RequestSnapshot must return StateSnapshot");

    // Mid-match late-join spectator connects -> receives Welcome + MatchStart(None) + StateSnapshot.
    let mut spectator = TestClient::connect(&url).await;
    spectator
        .send(&ClientMsg::JoinRoom {
            room_id: "heal-room".to_string(),
            player_name: "LateSpec".to_string(),
            role: SeatRole::Spectator,
            reconnect_token: None,
        })
        .await;

    match spectator.recv().await {
        ServerMsg::Welcome {
            your_slot, is_host, ..
        } => {
            assert_eq!(your_slot, None);
            assert!(!is_host);
        }
        other => panic!("expected Welcome for spectator, got {other:?}"),
    }
    match spectator.recv().await {
        ServerMsg::MatchStart(info) => {
            assert_eq!(info.your_slot, None);
            assert_eq!(info.tank_count, 2);
            assert_eq!(info.seed, 777);
        }
        other => panic!("expected MatchStart for spectator, got {other:?}"),
    }
    let (spec_snap_tick, spec_bytes) = match spectator.recv().await {
        ServerMsg::StateSnapshot { tick, state_bytes } => (tick, state_bytes),
        other => panic!("expected StateSnapshot for spectator, got {other:?}"),
    };
    let mut spec_battle =
        Battle::from_state_bytes(&spec_bytes).expect("decode spectator snapshot");
    assert_eq!(spec_battle.tick(), spec_snap_tick);

    // Step spectator to next checksum boundary (tick 25) and verify bit-exact sync!
    let target_tick = ((spec_snap_tick / 25) + 1) * 25;
    let mut spec_verified = false;
    while spec_battle.tick() < target_tick {
        if let ServerMsg::TickBroadcast(frame) = spectator.recv().await {
            if frame.tick > spec_battle.tick() {
                assert_eq!(step_local(&mut spec_battle, &frame.inputs), frame.tick);
                if frame.tick == target_tick {
                    assert_eq!(
                        frame.server_checksum,
                        Some(spec_battle.state_checksum()),
                        "late-join spectator must stay bit-exact at tick {target_tick}"
                    );
                    spec_verified = true;
                }
            }
        }
    }
    assert!(spec_verified);

    // Host triggers RestartRound -> both host and spectator receive StateSnapshot on round 2!
    host.send(&ClientMsg::HostCommand(HostAction::RestartRound))
        .await;

    let mut host_round2_sum = None;
    for _ in 0..128 {
        match host.recv().await {
            ServerMsg::StateSnapshot { state_bytes, .. } => {
                let b = Battle::from_state_bytes(&state_bytes).expect("decode host restart snap");
                if b.round_number() == 2 {
                    host_round2_sum = Some(b.state_checksum());
                    break;
                }
            }
            ServerMsg::TickBroadcast(_) => continue,
            other => panic!("unexpected msg for host on RestartRound: {other:?}"),
        }
    }

    let mut spec_round2_sum = None;
    for _ in 0..128 {
        match spectator.recv().await {
            ServerMsg::StateSnapshot { state_bytes, .. } => {
                let b = Battle::from_state_bytes(&state_bytes).expect("decode spec restart snap");
                if b.round_number() == 2 {
                    spec_round2_sum = Some(b.state_checksum());
                    break;
                }
            }
            ServerMsg::TickBroadcast(_) => continue,
            other => panic!("unexpected msg for spectator on RestartRound: {other:?}"),
        }
    }

    assert!(host_round2_sum.is_some(), "host must receive round-2 RestartRound snapshot");
    assert_eq!(
        host_round2_sum, spec_round2_sum,
        "host and spectator must snap to bit-exact same round-2 state"
    );

    host.close().await;
    spectator.close().await;
    server.shutdown().await;
}

#[test]
fn headless_4p_and_8p_pure_4399_tick_latency_and_bandwidth() {
    const TICKS: usize = 250;

    for total_tanks in [4u8, 8u8] {
        let mut room =
            Room::new_headless_benchmark(total_tanks, 4399).expect("create benchmark room");
        let mut total_elapsed = Duration::ZERO;
        let mut max_tick = Duration::ZERO;
        let mut total_bytes: usize = 0;

        for tick in 0..TICKS {
            let human_input = encode_input_byte(TankInput {
                forward: tick % 3 != 0,
                backward: false,
                left: tick % 7 < 2,
                right: tick % 11 == 0,
                fire: tick % 13 == 0,
            });
            room.set_slot_input(0, human_input);

            let t0 = Instant::now();
            let wire_bytes = room
                .step_headless_tick()
                .expect("headless tick must produce TickBroadcast");
            let dt = t0.elapsed();

            total_elapsed += dt;
            if dt > max_tick {
                max_tick = dt;
            }
            total_bytes += wire_bytes.len();

            // Verify every broadcast frame decodes cleanly.
            match ServerMsg::decode(&wire_bytes).expect("decode broadcast") {
                ServerMsg::TickBroadcast(frame) => {
                    assert_eq!(frame.inputs.len(), usize::from(total_tanks));
                    assert_eq!(frame.tick, (tick + 1) as u64);
                }
                other => panic!("expected TickBroadcast, got {other:?}"),
            }
        }

        let avg_tick_ms = total_elapsed.as_secs_f64() * 1000.0 / TICKS as f64;
        let max_tick_ms = max_tick.as_secs_f64() * 1000.0;
        let avg_bytes = total_bytes as f64 / TICKS as f64;
        let kbps_25hz = avg_bytes * 25.0 * 8.0 / 1000.0;

        println!(
            "[PURE-4399 {}P BENCH] ticks={} avg_tick={:.3} ms max_tick={:.3} ms avg_broadcast={:.2} B/tick bandwidth={:.3} kbps @25Hz",
            total_tanks, TICKS, avg_tick_ms, max_tick_ms, avg_bytes, kbps_25hz
        );

        assert!(
            avg_tick_ms < 40.0,
            "{total_tanks}P avg tick {avg_tick_ms:.3} ms must stay well below 40 ms 25Hz budget"
        );
        assert!(
            avg_bytes <= 26.0,
            "{total_tanks}P avg broadcast {avg_bytes:.2} B/tick exceeded ultra-compact budget"
        );
    }
}

async fn raw_http_request(addr: std::net::SocketAddr, request: &str) -> (String, Vec<u8>) {
    let stream = timeout(Duration::from_secs(5), TcpStream::connect(addr))
        .await
        .expect("http connect timeout")
        .expect("http connect failed");

    let mut pending = request.as_bytes();
    while !pending.is_empty() {
        stream.writable().await.expect("http writable");
        match stream.try_write(pending) {
            Ok(n) => pending = &pending[n..],
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => panic!("http write error: {e}"),
        }
    }

    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let read_result = timeout(Duration::from_secs(5), async {
        loop {
            stream.readable().await.expect("http readable");
            match stream.try_read(&mut buf) {
                Ok(0) => break,
                Ok(n) => raw.extend_from_slice(&buf[..n]),
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => panic!("http read error: {e}"),
            }
        }
    })
    .await;
    assert!(read_result.is_ok(), "http response read timed out");

    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("missing HTTP header terminator");
    let headers = String::from_utf8_lossy(&raw[..split]).into_owned();
    let body = raw[split + 4..].to_vec();
    (headers, body)
}

#[tokio::test]
async fn unified_single_port_serves_http_and_ws_with_online_modes() {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 8,
        tick_hz: 25,
        web_dir: Some(web_dir),
        ..ServerConfig::default()
    })
    .await
    .expect("spawn unified server");
    let addr = server.local_addr();

    // 1. GET / returns index.html with 200 OK
    let (hdr_index, body_index) = raw_http_request(
        addr,
        "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_index.starts_with("HTTP/1.1 200 OK"), "got: {hdr_index}");
    assert!(
        hdr_index.to_ascii_lowercase().contains("text/html"),
        "expected text/html: {hdr_index}"
    );
    assert!(
        hdr_index
            .to_ascii_lowercase()
            .contains("no-cache, no-store, must-revalidate"),
        "expected no-store cache header: {hdr_index}"
    );
    assert!(!body_index.is_empty());

    // 2. GET /api/health returns 200 OK JSON with rooms=0, tick_hz=25
    let (hdr_health, body_health) = raw_http_request(
        addr,
        "GET /api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_health.starts_with("HTTP/1.1 200 OK"), "got: {hdr_health}");
    let health_str = String::from_utf8(body_health).expect("utf8 health");
    assert_eq!(health_str, "{\"ok\":true,\"rooms\":0,\"tick_hz\":25}");

    // 3. GET /tank_wasm.wasm returns application/wasm with WASM magic header
    let (hdr_wasm, body_wasm) = raw_http_request(
        addr,
        "GET /tank_wasm.wasm HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_wasm.starts_with("HTTP/1.1 200 OK"), "got: {hdr_wasm}");
    assert!(
        hdr_wasm.to_ascii_lowercase().contains("application/wasm"),
        "expected application/wasm: {hdr_wasm}"
    );
    assert!(body_wasm.starts_with(b"\0asm"), "expected WASM binary magic");

    // 4. GET /api/replays returns valid JSON catalog
    let (hdr_replays, body_replays) = raw_http_request(
        addr,
        "GET /api/replays HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_replays.starts_with("HTTP/1.1 200 OK"), "got: {hdr_replays}");
    let replays_str = String::from_utf8(body_replays).expect("utf8 replays");
    assert!(replays_str.starts_with("{\"replays\":["), "got: {replays_str}");
    assert!(replays_str.contains(".ttrep"), "expected sample replay in catalog: {replays_str}");

    // 5. Security: path traversal -> 403, POST -> 405, missing file -> 404
    let (hdr_trav, _) = raw_http_request(
        addr,
        "GET /../Cargo.toml HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_trav.starts_with("HTTP/1.1 403 Forbidden"), "got: {hdr_trav}");

    let (hdr_post, _) = raw_http_request(
        addr,
        "POST / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(
        hdr_post.starts_with("HTTP/1.1 405 Method Not Allowed"),
        "got: {hdr_post}"
    );

    let (hdr_404, _) = raw_http_request(
        addr,
        "GET /definitely_does_not_exist.js HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_404.starts_with("HTTP/1.1 404 Not Found"), "got: {hdr_404}");

    // 6. Connect live WebSocket client on /ws on the EXACT same port and test Brawl + Large Maze + 2v2!
    let ws_url = format!("{}/ws", server.ws_url());
    let mut client = TestClient::connect(&ws_url).await;
    client
        .send(&ClientMsg::JoinRoom {
            room_id: "unified-2v2-brawl".to_string(),
            player_name: "HostWeb".to_string(),
            role: SeatRole::Human,
            reconnect_token: None,
        })
        .await;
    match client.recv().await {
        ServerMsg::Welcome {
            your_slot, is_host, ..
        } => {
            assert_eq!(your_slot, Some(0));
            assert!(is_host);
        }
        other => panic!("expected Welcome, got {other:?}"),
    }

    // Health endpoint now reflects 1 active room on the exact same port!
    let (_, body_health_after) = raw_http_request(
        addr,
        "GET /api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(
        String::from_utf8(body_health_after).unwrap(),
        "{\"ok\":true,\"rooms\":1,\"tick_hz\":25}"
    );

    // Enable Brawl + Large Maze + 2v2 and start match.
    client
        .send(&ClientMsg::HostCommand(HostAction::SetConfig(RoomConfig {
            max_tanks: 4,
            max_bullets: 5,
            use_smooth_collision: true,
            crate_max: 3,
            crate_interval_mult: 1.0,
            brawl_mode: true,
            large_maze: true,
            team_2v2: true,
        })))
        .await;
    client
        .send(&ClientMsg::HostCommand(HostAction::StartMatch {
            seed: Some(439901),
        }))
        .await;

    let start_info = loop {
        match client.recv().await {
            ServerMsg::LobbyUpdate { .. } => continue,
            ServerMsg::MatchStart(info) => break info,
            other => panic!("expected MatchStart, got {other:?}"),
        }
    };
    assert_eq!(start_info.tank_count, 4, "2v2 must auto-fill to 4 tanks");
    assert!(start_info.brawl_mode);
    assert!(start_info.spread_spawns);
    assert!(start_info.team_2v2);
    assert_eq!(
        start_info.fixed_maze.map(|m| (m.width, m.height)),
        Some((10, 7))
    );

    // Server broadcasts initial Brawl StateSnapshot right after MatchStart so client stays 0-desync!
    let snap_bytes = match client.recv().await {
        ServerMsg::StateSnapshot { tick, state_bytes } => {
            assert_eq!(tick, 0);
            state_bytes
        }
        other => panic!("expected initial brawl StateSnapshot, got {other:?}"),
    };
    let battle = Battle::from_state_bytes(&snap_bytes).expect("decode initial brawl snapshot");
    // Pure 4399 Shield rules: brawl_shield override & grace frames are removed.
    assert!(battle.is_team_2v2());
    assert_eq!(battle.maze().dimensions(), (10, 7));
    let render_snap = battle.snapshot();
    assert_eq!(render_snap.tanks().len(), 4);
    for t in render_snap.tanks() {
        assert_eq!(
            t.weapon,
            WeaponKind::Bullet,
            "online brawl mode now uses normal Bullet start with high-rate crates"
        );
    }
    let shield_count = render_snap
        .equipment()
        .iter()
        .filter(|eq| matches!(eq, EquipmentSnapshot::Shield { .. }))
        .count();
    assert_eq!(
        shield_count, 0,
        "online brawl mode does not grant starting shields (crates drop shields naturally)"
    );
    assert!(
        render_snap.crates().is_empty(),
        "online brawl mode waits for original first-wave timer instead of tick-0 spawn-kill crates"
    );

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn api_bots_and_live_1v1_master4399_subprocess_bot_zero_desync() {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 8,
        tick_hz: 25,
        web_dir: Some(web_dir),
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server with bots");
    let addr = server.local_addr();

    // 1. GET /api/bots returns all 5 bots with available:true
    let (hdr_bots, body_bots) = raw_http_request(
        addr,
        "GET /api/bots HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_bots.starts_with("HTTP/1.1 200 OK"), "got: {hdr_bots}");
    assert!(
        hdr_bots.to_ascii_lowercase().contains("application/json"),
        "expected application/json: {hdr_bots}"
    );
    let bots_str = String::from_utf8(body_bots).expect("utf8 bots json");
    assert!(bots_str.starts_with("{\"bots\":["), "got: {bots_str}");
    for expected in [
        "\"kind\":0,\"id\":\"laika\",\"name\":\"Laika\"",
        "\"kind\":1,\"id\":\"master\",\"name\":\"Master4399\"",
        "\"kind\":2,\"id\":\"sniper\",\"name\":\"Sniper\"",
        "\"kind\":3,\"id\":\"rusher\",\"name\":\"Rusher\"",
        "\"kind\":4,\"id\":\"trapper\",\"name\":\"Trapper\"",
    ] {
        assert!(
            bots_str.contains(expected),
            "missing bot catalog entry {expected} in {bots_str}"
        );
    }
    assert!(
        !bots_str.contains("\"available\":false"),
        "all 5 repo bots should be available: {bots_str}"
    );

    // 2. Host joins a 1v1 room, adds Master4399 (and tests duplicate naming + removal)
    let ws_url = format!("{}/ws", server.ws_url());
    let mut host = TestClient::connect(&ws_url).await;
    host.send(&ClientMsg::JoinRoom {
        room_id: "master-1v1".to_string(),
        player_name: "Challenger".to_string(),
        role: SeatRole::Human,
        reconnect_token: None,
    })
    .await;
    match host.recv().await {
        ServerMsg::Welcome {
            your_slot, is_host, ..
        } => {
            assert_eq!(your_slot, Some(0));
            assert!(is_host);
        }
        other => panic!("expected Welcome, got {other:?}"),
    }

    // Invalid bot_kind returns Error(400)
    host.send(&ClientMsg::HostCommand(HostAction::AddBot {
        bot_kind: 99,
    }))
    .await;
    match host.recv().await {
        ServerMsg::Error { code, .. } => assert_eq!(code, 400),
        other => panic!("expected Error(400) for invalid bot_kind, got {other:?}"),
    }

    // Add Master4399 twice -> Master4399, Master4399-2, then remove duplicate
    host.send(&ClientMsg::HostCommand(HostAction::AddBot {
        bot_kind: 1,
    }))
    .await;
    match host.recv().await {
        ServerMsg::LobbyUpdate { seats, .. } => {
            assert!(seats[1].occupied);
            assert!(seats[1].connected);
            assert!(seats[1].ready);
            assert_eq!(seats[1].role, SeatRole::BotBridge);
            assert_eq!(seats[1].name, "Master4399");
        }
        other => panic!("expected LobbyUpdate after AddBot(1), got {other:?}"),
    }

    host.send(&ClientMsg::HostCommand(HostAction::AddBot {
        bot_kind: 1,
    }))
    .await;
    match host.recv().await {
        ServerMsg::LobbyUpdate { seats, .. } => {
            assert!(seats[2].occupied);
            assert_eq!(seats[2].role, SeatRole::BotBridge);
            assert_eq!(seats[2].name, "Master4399-2");
        }
        other => panic!("expected LobbyUpdate after duplicate AddBot(1), got {other:?}"),
    }

    host.send(&ClientMsg::HostCommand(HostAction::RemoveLaika))
        .await;
    match host.recv().await {
        ServerMsg::LobbyUpdate { seats, .. } => {
            assert!(seats[1].occupied && seats[1].name == "Master4399");
            assert!(!seats[2].occupied);
        }
        other => panic!("expected LobbyUpdate after RemoveLaika, got {other:?}"),
    }

    // Start 1v1 match vs Master4399
    host.send(&ClientMsg::HostCommand(HostAction::StartMatch {
        seed: Some(439909),
    }))
    .await;

    let start_info = loop {
        match host.recv().await {
            ServerMsg::LobbyUpdate { .. } => continue,
            ServerMsg::MatchStart(info) => break info,
            other => panic!("expected MatchStart, got {other:?}"),
        }
    };
    assert_eq!(start_info.tank_count, 2);
    assert_eq!(start_info.seat_names, vec!["Challenger", "Master4399"]);

    let mut local_battle = Battle::new_random_round_with_options(
        usize::from(start_info.tank_count),
        start_info.options,
        start_info.fixed_maze,
        start_info.seed,
    )
    .expect("init local battle");

    // Step 25 ticks cleanly with live Master4399 inputs and verify bit-exact tick-25 checksum!
    let mut saw_bot_input = false;
    let mut verified_tick25 = false;
    while local_battle.tick() < 25 {
        let next_t = local_battle.tick() + 1;
        let inp = encode_input_byte(TankInput {
            forward: next_t % 2 == 0,
            backward: false,
            left: next_t % 5 == 0,
            right: false,
            fire: next_t == 8,
        });
        host.send(&ClientMsg::InputTick {
            tick: next_t,
            input_byte: inp,
            client_checksum: None,
        })
        .await;

        match host.recv().await {
            ServerMsg::TickBroadcast(frame) => {
                assert_eq!(frame.inputs.len(), 2);
                if frame.inputs[1] != 0 {
                    saw_bot_input = true;
                }
                assert_eq!(step_local(&mut local_battle, &frame.inputs), frame.tick);
                if frame.tick == 25 {
                    assert_eq!(
                        frame.server_checksum,
                        Some(local_battle.state_checksum()),
                        "1v1 Master4399 tick-25 checksum must match bit-exact (0 desync)"
                    );
                    verified_tick25 = true;
                }
            }
            ServerMsg::LobbyUpdate { .. } => {}
            other => panic!("unexpected msg during Master4399 1v1: {other:?}"),
        }
    }

    assert!(
        saw_bot_input,
        "Master4399 subprocess bot must emit live non-zero inputs within 25 ticks"
    );
    assert!(verified_tick25, "must verify tick-25 checksum");

    host.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn websocket_enforces_connection_cap_message_size_and_rate_limit() {
    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 4,
        max_ws_clients: 2,
        tick_hz: 25,
        web_dir: None,
    })
    .await
    .expect("spawn limited server");
    let url = server.ws_url();

    // 1. Connection cap: 2 WS clients succeed, 3rd is rejected with HTTP 503.
    let c1 = TestClient::connect(&url).await;
    let mut c2 = TestClient::connect(&url).await;
    let c3_res = tokio_tungstenite::connect_async(&url).await;
    assert!(
        c3_res.is_err(),
        "3rd WebSocket client must be rejected when max_ws_clients == 2"
    );

    // 2. Oversized binary frame (> 64 KiB) causes server to terminate that connection cleanly.
    let mut oversized = vec![0u8; 80 * 1024];
    oversized[0] = 1;
    c2.send_raw_binary(oversized).await;
    let closed_or_err = tokio::time::timeout(Duration::from_secs(2), c2.ws.next()).await;
    match closed_or_err {
        Ok(None) | Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_))) => {}
        other => panic!("expected oversized WS message to close connection, got {other:?}"),
    }

    // Wait briefly for slot release, then verify a new client can connect again.
    let mut c3 = None;
    for _ in 0..20 {
        if let Ok((ws, _)) = tokio_tungstenite::connect_async(&url).await {
            c3 = Some(TestClient { ws });
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let mut c3 = c3.expect("WS slot must be released after oversized client disconnects");

    // 3. Per-connection rate limit: bursting > 150 pings/s triggers Error(429).
    for i in 0..170u64 {
        c3.send(&ClientMsg::Ping { client_time_ms: i }).await;
    }
    let mut saw_429 = false;
    for _ in 0..175 {
        match tokio::time::timeout(Duration::from_millis(300), c3.ws.next()).await {
            Ok(Some(Ok(Message::Binary(bytes)))) => {
                if let Ok(ServerMsg::Error { code: 429, .. }) = ServerMsg::decode(&bytes) {
                    saw_429 = true;
                    break;
                }
            }
            _ => break,
        }
    }
    assert!(saw_429, "bursting >150 msgs/s must trigger Error(429)");

    c1.close().await;
    c3.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn api_mods_discovers_examples_serves_maps_vfx_and_blocks_traversal_and_bots() {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 4,
        tick_hz: 25,
        web_dir: Some(web_dir),
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server for mods test");
    let addr = server.local_addr();

    // 1. GET /api/mods discovers built-ins + crossroads + neon_arcade while skipping _templates.
    let (hdr_mods, body_mods) = raw_http_request(
        addr,
        "GET /api/mods HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_mods.starts_with("HTTP/1.1 200 OK"), "got: {hdr_mods}");
    assert!(
        hdr_mods.to_ascii_lowercase().contains("application/json"),
        "expected application/json: {hdr_mods}"
    );
    let mods_val: serde_json::Value =
        serde_json::from_slice(&body_mods).expect("valid /api/mods json");

    let skins = mods_val["skins"].as_array().expect("skins array");
    assert!(skins
        .iter()
        .any(|s| s["id"] == "4399_original" && s["builtin"] == true));
    assert!(!skins
        .iter()
        .any(|s| s["id"].as_str().unwrap_or("").starts_with('_')));

    let sounds = mods_val["sounds"].as_array().expect("sounds array");
    assert!(sounds
        .iter()
        .any(|s| s["id"] == "4399_original" && s["builtin"] == true));

    let maps = mods_val["maps"].as_array().expect("maps array");
    let crossroads = maps
        .iter()
        .find(|m| m["id"] == "crossroads")
        .expect("crossroads map must be discovered");
    assert_eq!(crossroads["width"], 7);
    assert_eq!(crossroads["height"], 5);
    assert_eq!(crossroads["url"], "/api/mods/maps/crossroads");
    assert_eq!(crossroads["builtin"], false);

    let vfx = mods_val["vfx"].as_array().expect("vfx array");
    assert!(vfx
        .iter()
        .any(|v| v["id"] == "classic" && v["builtin"] == true));
    let neon = vfx
        .iter()
        .find(|v| v["id"] == "neon_arcade")
        .expect("neon_arcade VFX must be discovered");
    assert_eq!(neon["url"], "/mods/vfx/neon_arcade/vfx.json");
    assert_eq!(neon["builtin"], false);

    let bots = mods_val["bots"].as_array().expect("bots array");
    assert!(bots.len() >= 5, "expected built-in bots in /api/mods");
    assert!(!bots
        .iter()
        .any(|b| b["id"].as_str().unwrap_or("").starts_with('_')));

    // 2. GET /api/mods/maps/crossroads returns valid 7x5 map JSON.
    let (hdr_map, body_map) = raw_http_request(
        addr,
        "GET /api/mods/maps/crossroads HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_map.starts_with("HTTP/1.1 200 OK"), "got: {hdr_map}");
    assert!(hdr_map.to_ascii_lowercase().contains("application/json"));
    let map_val: serde_json::Value =
        serde_json::from_slice(&body_map).expect("valid crossroads map json");
    assert_eq!(map_val["id"], "crossroads");
    assert_eq!(map_val["width"], 7);
    assert_eq!(map_val["height"], 5);
    assert!(!map_val["passages"].as_array().unwrap().is_empty());

    // 3. GET /mods/vfx/neon_arcade/vfx.json serves declarative VFX preset with application/json.
    let (hdr_vfx, body_vfx) = raw_http_request(
        addr,
        "GET /mods/vfx/neon_arcade/vfx.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_vfx.starts_with("HTTP/1.1 200 OK"), "got: {hdr_vfx}");
    assert!(hdr_vfx.to_ascii_lowercase().contains("application/json"));
    let vfx_val: serde_json::Value =
        serde_json::from_slice(&body_vfx).expect("valid neon_arcade vfx json");
    assert!(vfx_val["overrides"].is_object());

    // 4. Security: path traversal, _templates, and mods/bots are strictly rejected (403/404).
    for forbidden_path in [
        "/mods/skins/../../Cargo.toml",
        "/mods/skins/%2e%2e/%2e%2e/Cargo.toml",
        "/mods/bots/my_bot/bot.py",
        "/mods/_templates/bot_template/bot.py",
        "/mods/_templates/skin_template/pack.json",
        "/api/mods/maps/_templates",
        "/api/mods/maps/..%2f..%2fCargo.toml",
    ] {
        let req = format!("GET {forbidden_path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        let (hdr, _) = raw_http_request(addr, &req).await;
        assert!(
            hdr.starts_with("HTTP/1.1 403 Forbidden") || hdr.starts_with("HTTP/1.1 404 Not Found"),
            "expected 403/404 for {forbidden_path}, got: {hdr}"
        );
    }

    let (hdr_missing_map, _) = raw_http_request(
        addr,
        "GET /api/mods/maps/does_not_exist HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(
        hdr_missing_map.starts_with("HTTP/1.1 404 Not Found"),
        "expected 404 for unknown map, got: {hdr_missing_map}"
    );

    server.shutdown().await;
}

#[tokio::test]
async fn mods_hot_reload_discovers_new_skin_and_community_bot_without_restart() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temp_root = std::env::temp_dir().join(format!(
        "tank_server_hot_mods_{}_{}",
        std::process::id(),
        nanos
    ));
    let web_dir = temp_root.join("web");
    std::fs::create_dir_all(&web_dir).expect("create temp web dir");

    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 4,
        tick_hz: 25,
        web_dir: Some(web_dir),
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server with empty mods dir");
    let addr = server.local_addr();

    // Initially missing mods/ returns only built-in defaults without error.
    let (hdr0, body0) = raw_http_request(
        addr,
        "GET /api/mods HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr0.starts_with("HTTP/1.1 200 OK"));
    let v0: serde_json::Value = serde_json::from_slice(&body0).unwrap();
    assert_eq!(v0["skins"].as_array().unwrap().len(), 1);
    assert_eq!(v0["bots"].as_array().unwrap().len(), 5);

    // Drop a new skin mod and a new community bot while server is running!
    let skin_dir = temp_root.join("mods").join("skins").join("hot_skin");
    std::fs::create_dir_all(&skin_dir).unwrap();
    std::fs::write(
        skin_dir.join("pack.json"),
        r#"{"id":"hot_skin","name":"Hot Skin","author":"Tester","version":"1.0","description":"Live drop"}"#,
    )
    .unwrap();

    let bot_dir = temp_root.join("mods").join("bots").join("hot_bot");
    std::fs::create_dir_all(&bot_dir).unwrap();
    let template_py = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../mods/_templates/bot_template/bot.py");
    std::fs::copy(&template_py, bot_dir.join("bot.py")).expect("copy template bot.py");
    std::fs::write(
        bot_dir.join("bot.json"),
        r#"{"id":"hot_bot","name":"HotBot","author":"Tester","version":"1.0","description":"Hot bot","command":["python","bot.py"]}"#,
    )
    .unwrap();

    // Next /api/mods and /api/bots calls see both immediately without restarting!
    let (_, body1) = raw_http_request(
        addr,
        "GET /api/mods HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    let v1: serde_json::Value = serde_json::from_slice(&body1).unwrap();
    assert!(v1["skins"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "hot_skin" && s["base_url"] == "/mods/skins/hot_skin"));
    assert!(v1["bots"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["id"] == "hot_bot" && b["builtin"] == false && b["available"] == true));

    let (_, body_bots) = raw_http_request(
        addr,
        "GET /api/bots HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    let bots_v: serde_json::Value = serde_json::from_slice(&body_bots).unwrap();
    assert!(bots_v["bots"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["id"] == "hot_bot" && b["kind"] == 10 && b["available"] == true));

    // Skin pack.json is served over HTTP, while bot.py MUST remain 403 Forbidden!
    let (hdr_skin, _) = raw_http_request(
        addr,
        "GET /mods/skins/hot_skin/pack.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_skin.starts_with("HTTP/1.1 200 OK"), "got: {hdr_skin}");

    let (hdr_bot_secret, _) = raw_http_request(
        addr,
        "GET /mods/bots/hot_bot/bot.py HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(
        hdr_bot_secret.starts_with("HTTP/1.1 403 Forbidden"),
        "mods/bots must NEVER be served over HTTP, got: {hdr_bot_secret}"
    );

    server.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_root);
}

#[tokio::test]
async fn custom_map_crossroads_wire_sync_and_zero_desync() {
    let map_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../mods/maps/crossroads/map.json");
    let crossroads_json =
        std::fs::read_to_string(&map_path).expect("read mods/maps/crossroads/map.json");

    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 8,
        tick_hz: 25,
        web_dir: None,
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server");
    let url = server.ws_url();

    let mut host = TestClient::connect(&url).await;
    let mut guest = TestClient::connect(&url).await;

    // 1. Host joins room -> slot 0, host.
    host.send(&ClientMsg::JoinRoom {
        room_id: "crossroads-room".to_string(),
        player_name: "MapHost".to_string(),
        role: SeatRole::Human,
        reconnect_token: None,
    })
    .await;
    match host.recv().await {
        ServerMsg::Welcome {
            your_slot, is_host, ..
        } => {
            assert_eq!(your_slot, Some(0));
            assert!(is_host);
        }
        other => panic!("expected Welcome for host, got {other:?}"),
    }

    // 2. Guest joins same room -> slot 1, non-host.
    guest
        .send(&ClientMsg::JoinRoom {
            room_id: "crossroads-room".to_string(),
            player_name: "MapGuest".to_string(),
            role: SeatRole::Human,
            reconnect_token: None,
        })
        .await;
    match guest.recv().await {
        ServerMsg::Welcome {
            your_slot, is_host, ..
        } => {
            assert_eq!(your_slot, Some(1));
            assert!(!is_host);
        }
        other => panic!("expected Welcome for guest, got {other:?}"),
    }
    // Drain host's LobbyUpdate from guest joining.
    match host.recv().await {
        ServerMsg::LobbyUpdate { .. } => {}
        other => panic!("expected LobbyUpdate for host, got {other:?}"),
    }

    // 3. Invalid custom map JSON from host is rejected with Error(400).
    let invalid_wire = CustomMapWire::new(Some("{not valid json".to_string()))
        .encode_client_set()
        .expect("encode invalid map wire");
    host.send_raw_binary(invalid_wire).await;
    match host.recv().await {
        ServerMsg::Error { code, .. } => assert_eq!(code, 400),
        other => panic!("expected Error(400) for invalid custom map, got {other:?}"),
    }

    // 4. Non-host guest sending SetCustomMap is ignored; then host sets crossroads map.
    let guest_attempt = CustomMapWire::new(Some(crossroads_json.clone()))
        .encode_client_set()
        .expect("encode guest wire");
    guest.send_raw_binary(guest_attempt).await;

    let set_wire = CustomMapWire::new(Some(crossroads_json.clone()))
        .encode_client_set()
        .expect("encode crossroads wire");
    host.send_raw_binary(set_wire).await;

    // Both host and guest receive CustomMapWire tag 8 with exact crossroads JSON.
    let host_sync_raw = host.recv_raw_binary().await;
    assert!(
        CustomMapWire::is_server_frame(&host_sync_raw),
        "host must receive CustomMapWire tag 8"
    );
    let host_sync =
        CustomMapWire::decode_server_sync(&host_sync_raw).expect("decode host CustomMapWire");
    assert_eq!(host_sync.custom_map_json.as_deref(), Some(crossroads_json.as_str()));

    let guest_sync_raw = guest.recv_raw_binary().await;
    assert!(
        CustomMapWire::is_server_frame(&guest_sync_raw),
        "guest must receive CustomMapWire tag 8"
    );
    let guest_sync =
        CustomMapWire::decode_server_sync(&guest_sync_raw).expect("decode guest CustomMapWire");
    assert_eq!(
        guest_sync.custom_map_json.as_deref(),
        Some(crossroads_json.as_str())
    );

    // 5. A new client joining a room with an active custom map receives Welcome then CustomMapWire tag 8 immediately.
    let mut lobby_spec = TestClient::connect(&url).await;
    lobby_spec
        .send(&ClientMsg::JoinRoom {
            room_id: "crossroads-room".to_string(),
            player_name: "LateJoiner".to_string(),
            role: SeatRole::Spectator,
            reconnect_token: None,
        })
        .await;
    match lobby_spec.recv().await {
        ServerMsg::Welcome { your_slot, .. } => assert_eq!(your_slot, None),
        other => panic!("expected Welcome for late lobby spectator, got {other:?}"),
    }
    let spec_sync_raw = lobby_spec.recv_raw_binary().await;
    assert!(
        CustomMapWire::is_server_frame(&spec_sync_raw),
        "new joiner must receive CustomMapWire tag 8 right after Welcome"
    );
    let spec_sync =
        CustomMapWire::decode_server_sync(&spec_sync_raw).expect("decode joiner CustomMapWire");
    assert_eq!(
        spec_sync.custom_map_json.as_deref(),
        Some(crossroads_json.as_str())
    );
    lobby_spec.close().await;

    // 6. Host starts match; both host and guest receive MatchStart carrying inline custom_map_json.
    host.send(&ClientMsg::HostCommand(HostAction::StartMatch {
        seed: Some(439975),
    }))
    .await;

    let (info_host, map_host) = loop {
        let raw = host.recv_raw_binary().await;
        match decode_server_msg_with_custom_map(&raw).expect("decode host MatchStart") {
            (ServerMsg::MatchStart(info), custom_map) => break (info, custom_map),
            (ServerMsg::LobbyUpdate { .. }, _) => continue,
            other => panic!("unexpected msg for host before MatchStart: {other:?}"),
        }
    };
    let (info_guest, map_guest) = loop {
        let raw = guest.recv_raw_binary().await;
        match decode_server_msg_with_custom_map(&raw).expect("decode guest MatchStart") {
            (ServerMsg::MatchStart(info), custom_map) => break (info, custom_map),
            (ServerMsg::LobbyUpdate { .. }, _) => continue,
            other => panic!("unexpected msg for guest before MatchStart: {other:?}"),
        }
    };

    assert_eq!(info_host.seed, 439975);
    assert_eq!(info_host.tank_count, 2);
    assert_eq!(info_host.your_slot, Some(0));
    assert_eq!(info_guest.your_slot, Some(1));
    assert_eq!(map_host.as_deref(), Some(crossroads_json.as_str()));
    assert_eq!(map_guest.as_deref(), Some(crossroads_json.as_str()));

    let spec_host =
        CustomMapSpec::from_json_str(map_host.as_deref().unwrap()).expect("parse host map spec");
    let spec_guest =
        CustomMapSpec::from_json_str(map_guest.as_deref().unwrap()).expect("parse guest map spec");

    let mut battle_host = Battle::new_configured_with_custom_map(
        usize::from(info_host.tank_count),
        info_host.options,
        spec_host,
        info_host.seed,
        info_host.spread_spawns,
        info_host.team_2v2,
    )
    .expect("init host custom map battle");
    let mut battle_guest = Battle::new_configured_with_custom_map(
        usize::from(info_guest.tank_count),
        info_guest.options,
        spec_guest,
        info_guest.seed,
        info_guest.spread_spawns,
        info_guest.team_2v2,
    )
    .expect("init guest custom map battle");

    assert_eq!(battle_host.maze().dimensions(), (7, 5));
    assert_eq!(battle_guest.maze().dimensions(), (7, 5));

    // 7. Simulate 30 ticks with 0 checksum desync on the custom 7x5 crossroads maze!
    let mut verified_tick25_host = false;
    let mut verified_tick25_guest = false;
    let mut tick_host = 0u64;
    let mut tick_guest = 0u64;

    while tick_host < 30 || tick_guest < 30 {
        if tick_host <= tick_guest && tick_host < 30 {
            let inp = encode_input_byte(TankInput {
                forward: tick_host % 2 == 0,
                backward: false,
                left: tick_host % 4 == 0,
                right: false,
                fire: tick_host == 6 || tick_host == 18,
            });
            host.send(&ClientMsg::InputTick {
                tick: tick_host,
                input_byte: inp,
                client_checksum: None,
            })
            .await;

            match host.recv().await {
                ServerMsg::TickBroadcast(frame) => {
                    assert_eq!(frame.inputs.len(), 2);
                    assert_eq!(step_local(&mut battle_host, &frame.inputs), frame.tick);
                    tick_host = frame.tick;
                    if frame.tick == 25 {
                        assert_eq!(
                            frame.server_checksum,
                            Some(battle_host.state_checksum()),
                            "host tick-25 checksum must match server bit-exact on crossroads"
                        );
                        verified_tick25_host = true;
                    }
                }
                ServerMsg::LobbyUpdate { .. } => {}
                other => panic!("unexpected msg for host during match: {other:?}"),
            }
        } else {
            let inp = encode_input_byte(TankInput {
                forward: tick_guest % 3 != 0,
                backward: false,
                left: false,
                right: tick_guest % 5 == 0,
                fire: tick_guest == 10,
            });
            guest
                .send(&ClientMsg::InputTick {
                    tick: tick_guest,
                    input_byte: inp,
                    client_checksum: None,
                })
                .await;

            match guest.recv().await {
                ServerMsg::TickBroadcast(frame) => {
                    assert_eq!(frame.inputs.len(), 2);
                    assert_eq!(step_local(&mut battle_guest, &frame.inputs), frame.tick);
                    tick_guest = frame.tick;
                    if frame.tick == 25 {
                        assert_eq!(
                            frame.server_checksum,
                            Some(battle_guest.state_checksum()),
                            "guest tick-25 checksum must match server bit-exact on crossroads"
                        );
                        verified_tick25_guest = true;
                    }
                }
                ServerMsg::LobbyUpdate { .. } => {}
                other => panic!("unexpected msg for guest during match: {other:?}"),
            }
        }
    }

    assert!(verified_tick25_host, "host must verify tick-25 checksum");
    assert!(verified_tick25_guest, "guest must verify tick-25 checksum");
    assert_eq!(
        battle_host.state_checksum(),
        battle_guest.state_checksum(),
        "host and guest must remain bit-exact after 30 ticks on crossroads"
    );

    // 8. Host clears custom map -> both receive CustomMapWire { custom_map_json: None }.
    let clear_wire = CustomMapWire::new(None)
        .encode_client_set()
        .expect("encode clear custom map");
    host.send_raw_binary(clear_wire).await;

    let mut host_cleared = false;
    for _ in 0..32 {
        let raw = host.recv_raw_binary().await;
        if CustomMapWire::is_server_frame(&raw) {
            let wire = CustomMapWire::decode_server_sync(&raw).expect("decode host clear wire");
            assert_eq!(wire.custom_map_json, None);
            host_cleared = true;
            break;
        }
    }
    assert!(host_cleared, "host must receive CustomMapWire(None) clear broadcast");

    let mut guest_cleared = false;
    for _ in 0..32 {
        let raw = guest.recv_raw_binary().await;
        if CustomMapWire::is_server_frame(&raw) {
            let wire = CustomMapWire::decode_server_sync(&raw).expect("decode guest clear wire");
            assert_eq!(wire.custom_map_json, None);
            guest_cleared = true;
            break;
        }
    }
    assert!(guest_cleared, "guest must receive CustomMapWire(None) clear broadcast");

    host.close().await;
    guest.close().await;
    server.shutdown().await;
}
