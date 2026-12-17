use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tank_core::{Battle, EquipmentSnapshot, TankInput, WeaponKind};
use tank_net::{
    decode_input_byte, encode_input_byte, ClientMsg, HostAction, MatchStartInfo, RoomConfig,
    SeatRole, ServerMsg,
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
            spread_spawns: false, mode: tank_core::MatchMode::Classic, brawl_mode: false,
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

    assert!(info_a.spread_spawns && info_b.spread_spawns);
    assert_eq!(info_a.fixed_maze.map(|m| (m.width, m.height)), Some((10, 7)));
    assert_eq!(info_a.fixed_maze, info_b.fixed_maze);
    let mut battle_a = Battle::new_configured_round(
        usize::from(info_a.tank_count),
        info_a.options,
        info_a.fixed_maze,
        info_a.seed,
        info_a.spread_spawns,
        info_a.team_2v2,
    )
    .expect("init battle A");
    let mut battle_b = Battle::new_configured_round(
        usize::from(info_b.tank_count),
        info_b.options,
        info_b.fixed_maze,
        info_b.seed,
        info_b.spread_spawns,
        info_b.team_2v2,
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
                forward: !tick_a.is_multiple_of(3),
                backward: false,
                left: tick_a.is_multiple_of(5),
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
                forward: tick_b.is_multiple_of(2),
                backward: false,
                left: false,
                right: tick_b.is_multiple_of(4),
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

    // Race: the second socket reaches the room before the old socket is closed.
    let mut early = TestClient::connect(&url).await;
    early.send(&ClientMsg::JoinRoom {
        room_id: "reclaim-room".into(), player_name: "ReclaimA".into(),
        role: SeatRole::Human, reconnect_token: Some(token_a),
    }).await;
    match early.recv().await {
        ServerMsg::Welcome {your_slot,reconnect_token,..} => {
            assert_eq!(your_slot,None);
            assert_ne!(reconnect_token,token_a);
        }
        other => panic!("unexpected early welcome: {other:?}"),
    }
    early.close().await;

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
        (25..=30).contains(&snap_tick),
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

    // Both triggers share a per-connection cooldown; an ordinary later request still works.
    tokio::time::sleep(Duration::from_millis(520)).await;
    host.send(&ClientMsg::RequestSnapshot { from_tick: 0 }).await;
    let mut requested_snap = false;
    for _ in 0..36 {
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
    let hdr_index_lower = hdr_index.to_ascii_lowercase();
    assert!(
        hdr_index_lower.contains("cache-control: no-cache\r\n"),
        "the page must always be revalidated: {hdr_index}"
    );
    assert!(!body_index.is_empty());
    let etag = hdr_index
        .lines()
        .find_map(|line| line.strip_prefix("ETag: "))
        .expect("static files carry an ETag")
        .trim()
        .to_owned();

    // 1b. Asking again with that ETag gets 304 and no body; a changed one gets the page.
    let (hdr_same, body_same) = raw_http_request(
        addr,
        &format!("GET / HTTP/1.1\r\nHost: localhost\r\nIf-None-Match: {etag}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(hdr_same.starts_with("HTTP/1.1 304 Not Modified"), "got: {hdr_same}");
    assert!(body_same.is_empty());
    let (hdr_other, _) = raw_http_request(
        addr,
        "GET / HTTP/1.1\r\nHost: localhost\r\nIf-None-Match: \"0-0\"\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_other.starts_with("HTTP/1.1 200 OK"), "got: {hdr_other}");

    // 2. GET /api/health returns 200 OK JSON with rooms=0, tick_hz=25
    let (hdr_health, body_health) = raw_http_request(
        addr,
        "GET /api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_health.starts_with("HTTP/1.1 200 OK"), "got: {hdr_health}");
    let health_str = String::from_utf8(body_health).expect("utf8 health");
    assert_eq!(health_str, "{\"ok\":true,\"rooms\":0,\"tick_hz\":25}");

    // 3. GET /pkg/tank_web_bg.wasm returns application/wasm with WASM magic header (and legacy /tank_wasm.wasm is 404)
    let (hdr_wasm, body_wasm) = raw_http_request(
        addr,
        "GET /pkg/tank_web_bg.wasm HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_wasm.starts_with("HTTP/1.1 200 OK"), "got: {hdr_wasm}");
    assert!(
        hdr_wasm.to_ascii_lowercase().contains("application/wasm"),
        "expected application/wasm: {hdr_wasm}"
    );
    assert!(body_wasm.starts_with(b"\0asm"), "expected WASM binary magic");
    // Loopback (desktop shell, local play) is never gzipped, even when the browser offers it.
    let (hdr_wasm_gz, body_wasm_gz) = raw_http_request(
        addr,
        "GET /pkg/tank_web_bg.wasm HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(!hdr_wasm_gz.to_ascii_lowercase().contains("content-encoding"), "got: {hdr_wasm_gz}");
    assert_eq!(body_wasm_gz, body_wasm);

    let (hdr_legacy, _) = raw_http_request(
        addr,
        "GET /tank_wasm.wasm HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(
        hdr_legacy.starts_with("HTTP/1.1 404 Not Found"),
        "legacy tank_wasm.wasm must be gone: {hdr_legacy}"
    );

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
            spread_spawns: false, mode: tank_core::MatchMode::Classic, brawl_mode: true,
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
            forward: next_t.is_multiple_of(2),
            backward: false,
            left: next_t.is_multiple_of(5),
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
        ..ServerConfig::default()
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
async fn api_mods_lists_packs_and_blocks_traversal_and_bots() {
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

    // 1. GET /api/mods lists built-ins while skipping _templates.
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

    assert!(mods_val.get("vfx").is_none(), "VFX mods were never used by the game");

    let bots = mods_val["bots"].as_array().expect("bots array");
    assert!(bots.len() >= 5, "expected built-in bots in /api/mods");
    assert!(!bots
        .iter()
        .any(|b| b["id"].as_str().unwrap_or("").starts_with('_')));

    // 2. The old VFX mod folder is no longer served.
    let (hdr_vfx, _) = raw_http_request(
        addr,
        "GET /mods/vfx/neon_arcade/vfx.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_vfx.starts_with("HTTP/1.1 404 Not Found"), "got: {hdr_vfx}");

    // 3. Security: path traversal, _templates, and mods/bots are strictly rejected (403/404).
    for forbidden_path in [
        "/mods/skins/../../Cargo.toml",
        "/mods/skins/%2e%2e/%2e%2e/Cargo.toml",
        "/mods/bots/my_bot/bot.py",
        "/mods/_templates/bot_template/bot.py",
        "/mods/_templates/skin_template/pack.json",
    ] {
        let req = format!("GET {forbidden_path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        let (hdr, _) = raw_http_request(addr, &req).await;
        assert!(
            hdr.starts_with("HTTP/1.1 403 Forbidden") || hdr.starts_with("HTTP/1.1 404 Not Found"),
            "expected 403/404 for {forbidden_path}, got: {hdr}"
        );
    }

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
async fn synced_client_tick64_checksum_never_triggers_false_snapshot_resync() {
    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 4,
        tick_hz: 120,
        web_dir: None,
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server");
    let mut host = TestClient::connect(&server.ws_url()).await;
    host.send(&ClientMsg::JoinRoom {
        room_id: "SYNC64".to_string(),
        player_name: "Host".to_string(),
        role: SeatRole::Human,
        reconnect_token: None,
    })
    .await;
    let _ = host.recv().await; // Welcome

    // Add 1 Laika bot and start match.
    host.send(&ClientMsg::HostCommand(HostAction::AddLaika))
        .await;
    let _ = host.recv().await; // LobbyUpdate
    host.send(&ClientMsg::HostCommand(HostAction::StartMatch {
        seed: Some(4399),
    }))
    .await;

    let mut local_battle = loop {
        match host.recv().await {
            ServerMsg::MatchStart(info) => {
                break Battle::new_configured_round(
                    usize::from(info.tank_count),
                    info.options,
                    info.fixed_maze,
                    info.seed,
                    info.spread_spawns,
                    info.team_2v2,
                )
                .expect("build local match battle");
            }
            ServerMsg::LobbyUpdate { .. } => continue,
            other => panic!("expected MatchStart, got {other:?}"),
        }
    };

    // Run through tick 64 sending aligned state_tick checksum at tick 64 (exact WASM runtime contract).
    let mut sent_tick64_checksum = false;
    while local_battle.tick() < 75 {
        match host.recv().await {
            ServerMsg::TickBroadcast(frame) => {
                let tick = step_local(&mut local_battle, &frame.inputs);
                assert_eq!(tick, frame.tick);

                let state_tick = local_battle.tick();
                let cs = (state_tick > 0 && state_tick % 64 == 0)
                    .then(|| local_battle.state_checksum());
                if cs.is_some() {
                    sent_tick64_checksum = true;
                }
                host.send(&ClientMsg::InputTick {
                    tick: state_tick,
                    input_byte: 0,
                    client_checksum: cs,
                })
                .await;
            }
            ServerMsg::StateSnapshot { tick, .. } => {
                panic!(
                    "synced client must NEVER receive false-positive StateSnapshot resync (got snapshot at tick {tick})"
                );
            }
            _ => {}
        }
    }
    assert!(sent_tick64_checksum, "must send and verify tick-64 checksum");
    host.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn auto_replay_http_save_list_download_and_server_recording() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temp_root = std::env::temp_dir().join(format!(
        "tank_server_auto_replays_{}_{}",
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
        auto_record_replays: true,
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server with auto_record_replays");
    let addr = server.local_addr();

    // 1. Build a valid .ttrep v2 replay and POST it to /api/replays/save?tag=local_1v1_r1
    let mut battle = Battle::new_random_round(
        2,
        tank_core::BattleSettings::default(),
        None,
        0x4399_1234,
    )
    .expect("create battle");
    let mut rec = tank_core::RoundRecorder::start(
        &battle,
        0x4399_1234,
        None,
        vec!["P1".to_string(), "Laika".to_string()],
    );
    let mut hits = Vec::new();
    for _ in 0..10 {
        let inputs = [TankInput::default(), TankInput::default()];
        battle.step_into(&inputs, &mut hits).unwrap();
        rec.record_tick_inputs(&[0, 0]);
    }
    let bytes = rec.build_replay(1).unwrap().encode().unwrap();

    // Send raw binary POST /api/replays/save
    let stream = tokio::net::TcpStream::connect(addr)
        .await
        .expect("connect tcp");
    let header = format!(
        "POST /api/replays/save?tag=local_1v1_r1 HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    let mut req_buf = header.into_bytes();
    req_buf.extend_from_slice(&bytes);
    let mut pending = req_buf.as_slice();
    while !pending.is_empty() {
        stream.writable().await.unwrap();
        match stream.try_write(pending) {
            Ok(n) => pending = &pending[n..],
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => panic!("write error: {e}"),
        }
    }
    let mut resp_raw = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        stream.readable().await.unwrap();
        match stream.try_read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => resp_raw.extend_from_slice(&tmp[..n]),
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => panic!("read error: {e}"),
        }
    }
    let split = resp_raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let hdr_save = String::from_utf8_lossy(&resp_raw[..split]).into_owned();
    assert!(hdr_save.starts_with("HTTP/1.1 200 OK"), "got: {hdr_save}");
    let save_json: serde_json::Value =
        serde_json::from_slice(&resp_raw[split + 4..]).expect("parse save json");
    assert_eq!(save_json["ok"], true);
    let saved_file = save_json["file"].as_str().unwrap().to_string();
    assert!(saved_file.ends_with(".ttrep"));

    // 2. GET /api/replays lists the newly recorded replay first with recorded: true
    let (hdr_list, body_list) = raw_http_request(
        addr,
        "GET /api/replays HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(hdr_list.starts_with("HTTP/1.1 200 OK"), "got: {hdr_list}");
    let list_json: serde_json::Value = serde_json::from_slice(&body_list).unwrap();
    let replays = list_json["replays"].as_array().unwrap();
    assert!(!replays.is_empty());
    assert_eq!(replays[0]["file"], saved_file);
    assert_eq!(replays[0]["recorded"], true);

    // 3. GET /replays/<saved_file> returns the exact .ttrep bytes
    let (hdr_dl, body_dl) = raw_http_request(
        addr,
        &format!("GET /replays/{saved_file} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(hdr_dl.starts_with("HTTP/1.1 200 OK"), "got: {hdr_dl}");
    assert_eq!(body_dl, bytes);

    // 4. Security: path traversal on /replays/ is rejected
    let (hdr_bad, _) = raw_http_request(
        addr,
        "GET /replays/../Cargo.toml HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(
        hdr_bad.starts_with("HTTP/1.1 403 Forbidden") || hdr_bad.starts_with("HTTP/1.1 404 Not Found"),
        "got: {hdr_bad}"
    );

    server.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_root);
}

#[tokio::test]
async fn server_host_set_teams_applies_arbitrary_1v2_teams_and_syncs_snapshot() {
    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 4,
        tick_hz: 25,
        web_dir: None,
        ..ServerConfig::default()
    })
    .await
    .expect("spawn server");
    let mut host = TestClient::connect(&server.ws_url()).await;
    host.send(&ClientMsg::JoinRoom {
        room_id: "FREE-TEAM-1V2".to_string(),
        player_name: "Host".to_string(),
        role: SeatRole::Human,
        reconnect_token: None,
    })
    .await;
    let _ = host.recv().await; // Welcome

    // Add 2 Laikas (total 3 tanks: 1v2 custom team!)
    host.send(&ClientMsg::HostCommand(HostAction::AddLaika))
        .await;
    let _ = host.recv().await;
    host.send(&ClientMsg::HostCommand(HostAction::AddLaika))
        .await;
    let _ = host.recv().await;

    // Assign arbitrary 1v2 teams: [0, 1, 1]
    let mut teams = [0u8; 8];
    teams[0] = 0;
    teams[1] = 1;
    teams[2] = 1;
    host.send(&ClientMsg::HostCommand(HostAction::SetTeams {
        len: 3,
        teams,
    }))
    .await;
    let _ = host.recv().await; // LobbyUpdate

    host.send(&ClientMsg::HostCommand(HostAction::StartMatch {
        seed: Some(439977),
    }))
    .await;
    let start_info = loop {
        match host.recv().await {
            ServerMsg::LobbyUpdate { .. } => continue,
            ServerMsg::MatchStart(info) => break info,
            other => panic!("expected MatchStart, got {other:?}"),
        }
    };
    assert_eq!(start_info.tank_count, 3);

    // Server broadcasts StateSnapshot immediately carrying custom_teams [0, 1, 1]!
    let snap_bytes = match host.recv().await {
        ServerMsg::StateSnapshot { state_bytes, .. } => state_bytes,
        other => panic!("expected initial custom-team StateSnapshot, got {other:?}"),
    };
    let battle = Battle::from_state_bytes(&snap_bytes).expect("decode custom-team snapshot");
    assert_eq!(battle.team_of(0), Some(0));
    assert_eq!(battle.team_of(1), Some(1));
    assert_eq!(battle.team_of(2), Some(1));

    host.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn live_online_bot_bridge_connect_plays_full_2v2_round_with_human_mouse_and_team_say() {
    use tank_arena::{run_connect, BotSpec, ConnectConfig};
    use tank_core::TtrepReplay;
    use tank_net::{decode_server_msg_ext, encode_client_input_ext, MouseAimInput};

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_root = std::env::temp_dir().join(format!("tank_t3_t4_live_{nanos}"));
    let temp_web = temp_root.join("web");
    std::fs::create_dir_all(&temp_web).unwrap();
    std::fs::write(temp_web.join("index.html"), "<html></html>").unwrap();

    // Unmodified official starter bot template (0 lines changed!)
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let starter_bot = repo_root
        .join("mods")
        .join("_templates")
        .join("bot_template")
        .join("bot.py");
    assert!(starter_bot.is_file(), "missing starter bot template");

    // Team-1 sender & receiver Python bots to verify online T4 `say` -> `team_msgs` + T2.1 `events`
    let team1_sender_py = temp_root.join("team1_sender.py");
    let team1_receiver_py = temp_root.join("team1_receiver.py");
    let receiver_log = temp_root.join("receiver_log.json");

    std::fs::write(
        &team1_sender_py,
        concat!(
            "import json, sys\n",
            "sent_plan = False\n",
            "for line in sys.stdin:\n",
            "    if not line.strip(): continue\n",
            "    obs = json.loads(line)\n",
            "    if obs.get('type') == 'end': break\n",
            "    t = int(obs.get('tick', 0))\n",
            "    act = {'round': obs.get('round'), 'tick': t, 'forward': True, 'fire': (t % 4 == 0)}\n",
            "    if (not sent_plan) and t >= 1:\n",
            "        act['say'] = 'online_team1_plan'\n",
            "        sent_plan = True\n",
            "    print(json.dumps(act), flush=True)\n",
        ),
    )
    .unwrap();

    let log_path_escaped = receiver_log.to_string_lossy().replace('\\', "/");
    std::fs::write(
        &team1_receiver_py,
        format!(
            concat!(
                "import json, sys\n",
                "team_msgs = []\n",
                "event_kinds = set()\n",
                "for line in sys.stdin:\n",
                "    if not line.strip(): continue\n",
                "    obs = json.loads(line)\n",
                "    if obs.get('type') == 'end':\n",
                "        with open('{log_path_escaped}', 'w', encoding='utf-8') as f:\n",
                "            json.dump({{'team_msgs': team_msgs, 'events': sorted(event_kinds)}}, f)\n",
                "        break\n",
                "    for m in (obs.get('team_msgs') or []):\n",
                "        team_msgs.append(m)\n",
                "    for ev in (obs.get('events') or []):\n",
                "        if isinstance(ev, dict) and 'kind' in ev:\n",
                "            event_kinds.add(ev['kind'])\n",
                "    t = int(obs.get('tick', 0))\n",
                "    print(json.dumps({{'round': obs.get('round'), 'tick': t, 'forward': True, 'left': True, 'fire': (t % 3 == 0)}}), flush=True)\n",
            ),
            log_path_escaped = log_path_escaped,
        ),
    )
    .unwrap();

    let server = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        max_rooms: 4,
        tick_hz: 100, // Fast 100Hz server clock so a full round finishes in ~1-2s
        web_dir: Some(temp_web),
        auto_record_replays: true,
        ..ServerConfig::default()
    })
    .await
    .expect("spawn live server");
    let ws_url = server.ws_url();

    // Slot 0: Human host in browser (Team 0)
    let mut host = TestClient::connect(&ws_url).await;
    host.send(&ClientMsg::JoinRoom {
        room_id: "LIVE-BRIDGE-2V2".to_string(),
        player_name: "WebHuman".to_string(),
        role: SeatRole::Human,
        reconnect_token: None,
    })
    .await;
    let _ = host.recv().await; // Welcome

    // Spawn 3 external `tank_arena::run_connect` bot bridges:
    // Slot 1: Unmodified starter_bot.py (Team 0, ally of WebHuman)
    // Slot 2: team1_sender.py (Team 1)
    // Slot 3: team1_receiver.py (Team 1)
    let ws1 = ws_url.clone();
    let starter_cmd = format!("cmd:python -u \"{}\"", starter_bot.display());
    let h_starter = tokio::task::spawn_blocking(move || {
        run_connect(&ConnectConfig {
            server: ws1,
            room: "LIVE-BRIDGE-2V2".to_string(),
            bot: BotSpec::parse(&starter_cmd).unwrap(),
            name: Some("StarterTemplate".to_string()),
            timeout_ms: 40,
            auto_ready: true,
            max_rounds: Some(1),
            portrait: None,
        })
    });

    // Wait for Slot 1 to join so seat order is deterministic (1, then 2, then 3)
    loop {
        if let ServerMsg::LobbyUpdate { seats, .. } = host.recv().await {
            if seats.iter().filter(|s| s.occupied).count() == 2 {
                break;
            }
        }
    }

    let ws2 = ws_url.clone();
    let sender_cmd = format!("cmd:python -u \"{}\"", team1_sender_py.display());
    let h_sender = tokio::task::spawn_blocking(move || {
        run_connect(&ConnectConfig {
            server: ws2,
            room: "LIVE-BRIDGE-2V2".to_string(),
            bot: BotSpec::parse(&sender_cmd).unwrap(),
            name: Some("Team1Sender".to_string()),
            timeout_ms: 40,
            auto_ready: true,
            max_rounds: Some(1),
            portrait: None,
        })
    });

    loop {
        if let ServerMsg::LobbyUpdate { seats, .. } = host.recv().await {
            if seats.iter().filter(|s| s.occupied).count() == 3 {
                break;
            }
        }
    }

    let ws3 = ws_url.clone();
    let recv_cmd = format!("cmd:python -u \"{}\"", team1_receiver_py.display());
    let h_receiver = tokio::task::spawn_blocking(move || {
        run_connect(&ConnectConfig {
            server: ws3,
            room: "LIVE-BRIDGE-2V2".to_string(),
            bot: BotSpec::parse(&recv_cmd).unwrap(),
            name: Some("Team1Receiver".to_string()),
            timeout_ms: 40,
            auto_ready: true,
            max_rounds: Some(1),
            portrait: None,
        })
    });

    loop {
        if let ServerMsg::LobbyUpdate { seats, .. } = host.recv().await {
            if seats.iter().filter(|s| s.occupied).count() == 4
                && seats.iter().skip(1).take(3).all(|s| s.ready)
            {
                break;
            }
        }
    }

    // Configure 2v2 teams [0, 0, 1, 1] and small open 4x3 maze / default config for fast round completion
    let mut teams = [0u8; 8];
    teams[0] = 0;
    teams[1] = 0;
    teams[2] = 1;
    teams[3] = 1;
    host.send(&ClientMsg::HostCommand(HostAction::SetTeams {
        len: 4,
        teams,
    }))
    .await;
    let _ = host.recv().await;

    host.send(&ClientMsg::HostCommand(HostAction::StartMatch {
        seed: Some(439909),
    }))
    .await;

    // Human host plays actively with Classic Mouse (mode = 1) and checks that Team 0 NEVER receives Team 1's `say`!
    let mut host_battle: Option<Battle> = None;
    let mut hits = Vec::new();
    let mut host_leaked_enemy_msg = false;

    loop {
        let Some(Ok(Message::Binary(raw))) =
            tokio::time::timeout(Duration::from_secs(15), host.ws.next())
                .await
                .expect("timed out waiting for round completion")
        else {
            break;
        };
        let (msg, mouse_aims, net_team_msgs) = decode_server_msg_ext(&raw).expect("decode ext");
        for m in &net_team_msgs {
            if m.text.contains("online_team1_plan") {
                host_leaked_enemy_msg = true;
            }
        }
        match msg {
            ServerMsg::LobbyUpdate { .. } => {}
            ServerMsg::MatchStart(info) => {
                host_battle = Some(
                    Battle::new_configured_round(
                        usize::from(info.tank_count),
                        info.options,
                        info.fixed_maze,
                        info.seed,
                        info.spread_spawns,
                        info.team_2v2,
                    )
                    .unwrap(),
                );
            }
            ServerMsg::StateSnapshot { state_bytes, .. } => {
                host_battle = Some(Battle::from_state_bytes(&state_bytes).unwrap());
            }
            ServerMsg::TickBroadcast(frame) => {
                let b = host_battle.as_mut().expect("host battle initialized");
                let prev_round = b.round_number();
                let mut inps = Vec::with_capacity(frame.inputs.len());
                for (idx, &byte) in frame.inputs.iter().enumerate() {
                    inps.push(tank_net::decode_input_byte(byte));
                    match mouse_aims.get(idx).copied().flatten() {
                        Some(m) if m.mode == 1 => {
                            let p = tank_core::Point::new(f64::from(m.x), f64::from(m.y));
                            b.set_mouse_aim(idx, Some(p));
                            b.set_remote_aim(idx, Some(p));
                        }
                        Some(m) if m.mode == 2 => {
                            let p = tank_core::Point::new(f64::from(m.x), f64::from(m.y));
                            b.set_mouse_aim(idx, None);
                            b.set_remote_aim(idx, Some(p));
                        }
                        _ => {
                            b.set_mouse_aim(idx, None);
                            b.set_remote_aim(idx, None);
                        }
                    }
                }
                b.step_into(&inps, &mut hits).unwrap();
                if let Some(cs) = frame.server_checksum {
                    assert_eq!(b.state_checksum(), cs, "human host must stay bit-exact");
                }
                // Drive WebHuman forward + fire with Classic Mouse aim!
                let fire_bit = if frame.tick % 3 == 0 { 0x11u8 } else { 0x01u8 };
                let aim = MouseAimInput::new(
                    1,
                    160.0 + ((frame.tick % 40) as f64) * 3.0,
                    140.0 + ((frame.tick % 30) as f64) * 2.0,
                );
                let out = encode_client_input_ext(b.tick(), fire_bit, None, aim, None);
                host.send_raw_binary(out).await;

                if b.round_number() != prev_round {
                    break;
                }
            }
            other => panic!("unexpected server msg: {other:?}"),
        }
    }

    assert!(
        !host_leaked_enemy_msg,
        "Team 0 human host must NEVER receive Team 1's `say` over WebSocket"
    );

    let rep_starter = h_starter.await.unwrap().expect("starter bot connect ok");
    let rep_sender = h_sender.await.unwrap().expect("team1 sender connect ok");
    let rep_receiver = h_receiver.await.unwrap().expect("team1 receiver connect ok");
    assert_eq!(rep_starter.rounds_completed, 1);
    assert_eq!(rep_sender.rounds_completed, 1);
    assert_eq!(rep_receiver.rounds_completed, 1);
    assert!(rep_starter.ticks_simulated > 20);

    // Verify Team 1 receiver got Team 1 sender's `say` AND T2.1 `events`!
    let log_raw = std::fs::read_to_string(&receiver_log).expect("read receiver_log.json");
    let log_json: serde_json::Value = serde_json::from_str(&log_raw).unwrap();
    let got_msgs = log_json["team_msgs"].as_array().unwrap();
    assert!(
        got_msgs
            .iter()
            .any(|m| m["from"] == 2 && m["text"] == "online_team1_plan"),
        "Team 1 receiver must receive Team 1 sender's `online_team1_plan`, got: {got_msgs:?}"
    );
    let got_events = log_json["events"].as_array().unwrap();
    assert!(
        got_events.iter().any(|e| e == "weapon_fired"),
        "online bot must receive T2.1 `weapon_fired` events, got: {got_events:?}"
    );
    assert!(
        got_events.iter().any(|e| e == "kill"),
        "online bot must receive T2.1 `kill` events in full round, got: {got_events:?}"
    );

    // Verify server auto-recorded `.ttrep` v2 replay contains the team message!
    host.close().await;
    server.shutdown().await;

    let replays_dir = temp_root.join("replays");
    let mut found_team_msg_in_replay = false;
    if let Ok(entries) = std::fs::read_dir(&replays_dir) {
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|s| s.to_str()) == Some("ttrep") {
                let rep = TtrepReplay::load_from_file(entry.path()).expect("decode server ttrep");
                if rep
                    .team_messages()
                    .iter()
                    .any(|&(_, slot, txt)| slot == 2 && txt == "online_team1_plan")
                {
                    found_team_msg_in_replay = true;
                }
            }
        }
    }
    assert!(
        found_team_msg_in_replay,
        "server `.ttrep` v2 replay must persist `online_team1_plan` team message"
    );

    let _ = std::fs::remove_dir_all(&temp_root);
}

// T6.11: send the complete sub-tick burst in one websocket flush; no sleeps between
// key events. Each observation below is an actual authoritative 25 Hz broadcast.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t611_loopback_fire_edges_explicit_reset_and_pure_five_key_bridge() {
    let srv = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        auto_record_replays: false,
        ..ServerConfig::default()
    })
    .await
    .unwrap();
    let mut human = TestClient::connect(&srv.ws_url()).await;
    let mut bot = TestClient::connect(&srv.ws_url()).await;
    for (c, role) in [
        (&mut human, SeatRole::Human),
        (&mut bot, SeatRole::BotBridge),
    ] {
        c.send(&ClientMsg::JoinRoom {
            room_id: "t611edges".into(),
            player_name: format!("{role:?}"),
            role,
            reconnect_token: None,
        })
        .await;
        assert!(matches!(c.recv().await, ServerMsg::Welcome { .. }));
        c.send(&ClientMsg::SetReady { ready: true }).await;
    }
    human
        .send(&ClientMsg::HostCommand(HostAction::StartMatch {
            seed: Some(4399),
        }))
        .await;
    let mut reference = loop {
        match human.recv().await {
            ServerMsg::MatchStart(i) => {
                break Battle::new_configured_round(
                    usize::from(i.tank_count),
                    i.options,
                    i.fixed_maze,
                    i.seed,
                    i.spread_spawns,
                    i.team_2v2,
                )
                .unwrap()
            }
            ServerMsg::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    };
    async fn tick(c: &mut TestClient, reference: &mut Battle) -> tank_net::TickFrame {
        loop {
            let (msg, aims, _) =
                tank_net::decode_server_msg_ext(&c.recv_raw_binary().await).unwrap();
            if let ServerMsg::TickBroadcast(frame) = msg {
                assert!(
                    aims.get(1).copied().flatten().is_none(),
                    "bot must not broadcast either aim mode"
                );
                if frame.tick <= reference.tick() {
                    continue;
                }
                assert_eq!(frame.tick, reference.tick() + 1);
                step_local(reference, &frame.inputs); // strictly 5-key reference; never applies mouse aim
                if let Some(checksum) = frame.server_checksum {
                    assert_eq!(checksum, reference.state_checksum());
                }
                return frame;
            }
        }
    }
    async fn burst(c: &mut TestClient, tick: u64, keys: &[u8]) {
        for &key in keys {
            let msg = if key == 0x80 {
                ClientMsg::ResetHumanInput { tick }
            } else {
                ClientMsg::InputTick {
                    tick,
                    input_byte: key,
                    client_checksum: None,
                }
            };
            c.ws.feed(Message::Binary(msg.encode())).await.unwrap();
        }
        c.ws.flush().await.unwrap();
    }
    let first = tick(&mut human, &mut reference).await;
    burst(&mut human, first.tick, &[16, 0]).await;
    let t = tick(&mut human, &mut reference).await;
    assert_eq!(t.inputs[0], 16);
    assert_eq!(tick(&mut human, &mut reference).await.inputs[0], 0);
    // Three presses in one inter-tick interval; latest axis (forward) applies right away.
    burst(&mut human, reference.tick(), &[16, 0, 16, 0, 16, 1]).await;
    for expected in [17, 1, 17, 1, 17, 1] {
        assert_eq!(tick(&mut human, &mut reference).await.inputs[0], expected);
    }
    burst(&mut human, reference.tick(), &[16, 16]).await;
    for _ in 0..3 {
        assert_eq!(tick(&mut human, &mut reference).await.inputs[0], 16);
    }
    burst(&mut human, reference.tick(), &[0, 16, 0, 16, 0, 0x80]).await;
    for _ in 0..3 {
        assert_eq!(tick(&mut human, &mut reference).await.inputs[0], 0);
    }
    for mode in [1, 2] {
        let bytes = tank_net::encode_client_input_ext(
            reference.tick(),
            8,
            None,
            tank_net::MouseAimInput::new(mode, 0.0, 0.0),
            None,
        );
        bot.send_raw_binary(bytes).await;
        let t = tick(&mut human, &mut reference).await;
        assert_eq!(t.inputs[1], 8, "bot turning key must not be delayed");
    }
    while reference.tick() < 25 {
        tick(&mut human, &mut reference).await;
    }
    human
        .send(&ClientMsg::RequestSnapshot {
            from_tick: reference.tick(),
        })
        .await;
    loop {
        let raw = human.recv_raw_binary().await;
        let (msg, _, _) = tank_net::decode_server_msg_ext(&raw).unwrap();
        match msg {
            ServerMsg::TickBroadcast(frame) => {
                step_local(&mut reference, &frame.inputs);
            }
            ServerMsg::StateSnapshot { tick, state_bytes } if tick == reference.tick() => {
                let server_battle = Battle::from_state_bytes(&state_bytes).unwrap();
                assert_eq!(
                    server_battle.snapshot().tanks()[1].pose.angle_deg,
                    reference.snapshot().tanks()[1].pose.angle_deg
                );
                assert_eq!(server_battle.state_checksum(), reference.state_checksum());
                break;
            }
            _ => {}
        }
    }
    human.close().await;
    bot.close().await;
    srv.shutdown().await;
}

// Run the IDENTICAL Python file in all three supported bot hosts. The live room contains
// external run_connect (seat 1), internal community ModBot (seat 2) and an enemy ModBot.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t611_team_qa_across_arena_external_bridge_and_internal_modbot() {
    use std::fs;
    use tank_arena::{run_arena, run_connect, ArenaConfig, BotSpec, ConnectConfig};
    let root = std::env::temp_dir().join(format!(
        "tank611qa-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let dir = root.join("mods/bots/teamqa");
    let web = root.join("web");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&web).unwrap();
    let script = dir.join("bot.py");
    fs::write(&script, include_bytes!("fixtures/team_qa.py")).unwrap();
    fs::write(dir.join("bot.json"),r##"{"id":"teamqa","name":"TeamQA","author":"T6","version":"1","color":"#458","command":["python","bot.py"]}"##).unwrap();
    let cmd = format!("python -u \"{}\"", script.display());
    let check_traces = || {
        for (slot, expected) in [
            (1, vec!["Q2", "A2:Q1"]),
            (2, vec!["Q1", "A1:Q2"]),
            (3, vec![]),
        ] {
            let path = dir.join(format!("obs-{slot}.jsonl"));
            let raw = fs::read_to_string(&path).unwrap();
            let mut got = Vec::new();
            for line in raw.lines() {
                let messages: Vec<serde_json::Value> = serde_json::from_str(line).unwrap();
                for msg in messages {
                    got.push(msg["text"].as_str().unwrap().to_owned());
                }
            }
            assert_eq!(got, expected, "team-filtered observation of {slot}");
            fs::remove_file(path).unwrap();
        }
    };
    let check_replay = |replay: &tank_core::TtrepReplay| {
        // The arena recording and the authoritative server recording preserve every seat.
        let board = replay.display_at(32);
        for id in 1..4 {
            assert_eq!(board.thought(id,32),Some(format!("S{id}你好世界🍎💡").as_str()));
            assert_eq!(board.profile(id),Some(&tank_core::BotProfile::new("TeamQA","T6","1","#458")));
        }
        assert!(!replay.encode().unwrap().windows(6).any(|s| s==b"bot.py"));
        let msgs = replay.team_messages();
        for (slot, text) in [
            (1, "Q1"),
            (2, "Q2"),
            (3, "private-other-team"),
            (1, "A1:Q2"),
            (2, "A2:Q1"),
        ] {
            assert_eq!(
                msgs.iter()
                    .filter(|(_, s, t)| *s == slot && *t == text)
                    .count(),
                1,
                "{slot}/{text}: {msgs:?}"
            );
        }
    };
    let answer = BotSpec::Command(cmd.clone());
    let arena = run_arena(&ArenaConfig {
        bots: vec![
            BotSpec::Dummy,
            answer.clone(),
            answer.clone(),
            answer.clone(),
        ],
        teams: Some(vec![0, 0, 0, 1]),
        max_ticks: 42,
        seed: 4399,
        timeout_ms: 1000,
        ..ArenaConfig::default()
    })
    .unwrap();
    check_replay(&arena.replay);
    check_traces();

    let srv = spawn_server(ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        web_dir: Some(web),
        auto_record_replays: true,
        ..ServerConfig::default()
    })
    .await
    .unwrap();
    let addr = srv.local_addr();
    let mut host = TestClient::connect(&srv.ws_url()).await;
    host.send(&ClientMsg::JoinRoom {
        room_id: "t611qa".into(),
        player_name: "Host".into(),
        role: SeatRole::Human,
        reconnect_token: None,
    })
    .await;
    assert!(matches!(host.recv().await, ServerMsg::Welcome { .. }));
    host.send(&ClientMsg::SetReady { ready: true }).await;
    // Finite-lived byte-transparent pipe, solely to close the real blocking bridge after the assertions.
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_url = format!("ws://{}", proxy.local_addr().unwrap());
    let (stop, done) = tokio::sync::oneshot::channel::<()>();
    let pump = tokio::spawn(async move {
        let (mut front, _) = proxy.accept().await.unwrap();
        let mut back = TcpStream::connect(addr).await.unwrap();
        tokio::select! {_ = tokio::io::copy_bidirectional(&mut front,&mut back)=>{},_ = done=>{}}
    });
    let bridge = tokio::task::spawn_blocking(move || {
        run_connect(&ConnectConfig {
            server: proxy_url,
            room: "t611qa".into(),
            bot: answer,
            name: Some("QA-bridge".into()),
            timeout_ms: 150,
            auto_ready: true,
            max_rounds: None,
            portrait: None,
        })
    });
    loop {
        if let ServerMsg::LobbyUpdate { seats, .. } = host.recv().await {
            if seats.get(1).is_some_and(|s| s.occupied && s.ready) {
                break;
            }
        }
    }
    host.send(&ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 10 }))
        .await;
    host.send(&ClientMsg::HostCommand(HostAction::AddBot { bot_kind: 10 }))
        .await;
    host.send(&ClientMsg::HostCommand(HostAction::SetTeams {
        len: 4,
        teams: [0, 0, 0, 1, 255, 255, 255, 255],
    }))
    .await;
    host.send(&ClientMsg::HostCommand(HostAction::StartMatch {
        seed: Some(4399),
    }))
    .await;
    let mut got = Vec::new();
    let mut host_board = tank_core::DisplayBoard::default();
    let mut audience = TestClient::connect(&srv.ws_url()).await;
    audience.send(&ClientMsg::JoinRoom {
        room_id: "t611qa".into(), player_name: "Spectator".into(),
        role: SeatRole::Spectator, reconnect_token: None,
    }).await;
    loop {
        let (msg, _, msgs, _, display) =
            tank_net::decode_server_display(&host.recv_raw_binary().await).unwrap();
        let tick = match &msg {
            ServerMsg::TickBroadcast(f)=>f.tick, ServerMsg::StateSnapshot{tick,..}=>*tick, _=>0,
        };
        for event in &display {
            assert!(!matches!(event,tank_core::DisplayEvent::Thought{slot:3,..}));
            host_board.apply(tick,event);
        }
        got.extend(msgs.into_iter().map(|m| (m.from, m.text)));
        match msg {
            ServerMsg::TickBroadcast(f) if f.tick >= 48 => break,
            ServerMsg::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
    assert!(host_board.thought(1,48).is_some() && host_board.thought(2,48).is_some());
    assert_eq!(host_board.thought(3,48),None);
    assert_eq!(host_board.profile(3).unwrap().color, "#458");
    let mut all = tank_core::DisplayBoard::default();
    let mut public_chat = Vec::new();
    loop {
        let (msg,_,chat,_,events) = tank_net::decode_server_display(&audience.recv_raw_binary().await).unwrap();
        let tick = match &msg { ServerMsg::TickBroadcast(f)=>f.tick,
            ServerMsg::StateSnapshot{tick,..}=>*tick,_=>0 };
        for event in events {all.apply(tick,&event);}
        public_chat.extend(chat);
        if tick>=48 {break;}
    }
    assert_eq!(all.thought(3,48),Some("S3你好世界🍎💡"));
    assert!(public_chat.iter().any(|m|m.from==3 && m.text=="private-other-team"));
    audience.close().await;
    assert_eq!(
        got.len(),
        4,
        "expected only allied, nonduplicate WS messages: {got:?}"
    );
    for (slot, text) in [(1, "Q1"), (2, "Q2"), (1, "A1:Q2"), (2, "A2:Q1")] {
        assert!(got.contains(&(slot, text.into())));
    }
    host.send(&ClientMsg::HostCommand(HostAction::RestartRound))
        .await;
    loop {
        if let ServerMsg::StateSnapshot { tick, .. } = host.recv().await {
            if tick >= 48 {
                break;
            }
        }
    }
    let _ = stop.send(());
    pump.await.unwrap();
    let _closed_transport = timeout(Duration::from_secs(5), bridge)
        .await
        .expect("bridge stops on closed transport")
        .unwrap();
    check_traces();
    let rep = fs::read_dir(root.join("replays"))
        .unwrap()
        .flatten()
        .find(|e| e.path().extension().is_some_and(|a| a == "ttrep"))
        .unwrap();
    check_replay(&tank_core::TtrepReplay::load_from_file(rep.path()).unwrap());
    host.close().await;
    srv.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
