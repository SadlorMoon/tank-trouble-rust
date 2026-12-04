use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use tank_arena::replay_io::ArenaReplay;
use tank_core::{
    Battle, BattleOptions, MazeOptions, Point, TankInput, TeamPingKind, MAX_TANKS,
};
use tank_ladder::{
    LadderSnapshot, ReplaySummary, TrackId, VerifyReplayRequest, VerifyReplayResponse,
};
use tank_net::{
    decode_input_byte, encode_input_byte, ClientMsg, HostAction, MatchStartInfo, NetPing,
    RoomConfig, SeatRole, ServerMsg, TickFrame,
};
use tank_server::room::ActiveMatch;
use tank_server::{start_server, ServerConfig};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

type WsClient = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn connect_client(url: &str) -> WsClient {
    let (ws, _) = timeout(Duration::from_secs(5), connect_async(url))
        .await
        .expect("ws connect timed out")
        .expect("ws connect failed");
    ws
}

async fn send_msg(ws: &mut WsClient, msg: &ClientMsg) {
    ws.send(Message::Binary(msg.encode()))
        .await
        .expect("ws send failed");
}

async fn recv_msg(ws: &mut WsClient) -> ServerMsg {
    let item = timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("ws recv timed out")
        .expect("ws stream closed unexpectedly")
        .expect("ws recv error");
    match item {
        Message::Binary(bytes) => ServerMsg::decode(&bytes).expect("failed to decode ServerMsg"),
        other => panic!("expected binary ServerMsg, got {other:?}"),
    }
}

async fn recv_until<F, T>(ws: &mut WsClient, mut pred: F) -> T
where
    F: FnMut(ServerMsg) -> Option<T>,
{
    for _ in 0..200 {
        let msg = recv_msg(ws).await;
        if let Some(found) = pred(msg) {
            return found;
        }
    }
    panic!("did not receive expected ServerMsg within 200 messages");
}

#[tokio::test]
async fn end_to_end_two_clients_plus_laika_deterministic_checksum_sync() {
    let server = start_server(ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        max_rooms: 8,
        tick_hz: 100,
        verbose: false,
        ..ServerConfig::default()
    })
    .await
    .expect("start_server failed");
    let url = server.ws_url();

    let mut client_a = connect_client(&url).await;
    let mut client_b = connect_client(&url).await;

    // 1. Both clients join the same room.
    send_msg(
        &mut client_a,
        &ClientMsg::JoinRoom {
            room_id: "arena-det".into(),
            player_name: "Alice".into(),
            role: SeatRole::Human,
            preferred_team: None,
        },
    )
    .await;
    let welcome_a = recv_msg(&mut client_a).await;
    assert!(matches!(
        welcome_a,
        ServerMsg::Welcome {
            your_slot: Some(0),
            is_host: true,
            ..
        }
    ));
    let _lobby_a = recv_msg(&mut client_a).await;

    send_msg(
        &mut client_b,
        &ClientMsg::JoinRoom {
            room_id: "arena-det".into(),
            player_name: "Bob".into(),
            role: SeatRole::BotBridge,
            preferred_team: None,
        },
    )
    .await;
    let welcome_b = recv_msg(&mut client_b).await;
    assert!(matches!(
        welcome_b,
        ServerMsg::Welcome {
            your_slot: Some(1),
            is_host: false,
            ..
        }
    ));

    // 2. Non-host command must be rejected with 403 Error.
    send_msg(
        &mut client_b,
        &ClientMsg::HostCommand(HostAction::AddLaika { team: None }),
    )
    .await;
    let err_code = recv_until(&mut client_b, |m| match m {
        ServerMsg::Error { code, .. } => Some(code),
        _ => None,
    })
    .await;
    assert_eq!(err_code, 403);

    // 3. Host adds a server-side Laika bot and starts a seeded match.
    send_msg(
        &mut client_a,
        &ClientMsg::HostCommand(HostAction::AddLaika { team: None }),
    )
    .await;
    let seats_with_laika = recv_until(&mut client_a, |m| match m {
        ServerMsg::LobbyUpdate { seats, .. }
            if seats
                .iter()
                .any(|s| s.occupied && s.role == SeatRole::ServerLaika) =>
        {
            Some(seats)
        }
        _ => None,
    })
    .await;
    assert_eq!(seats_with_laika.iter().filter(|s| s.occupied).count(), 3);

    send_msg(
        &mut client_a,
        &ClientMsg::HostCommand(HostAction::StartMatch {
            seed: Some(20260401),
        }),
    )
    .await;

    let start_a: MatchStartInfo = recv_until(&mut client_a, |m| match m {
        ServerMsg::MatchStart(info) => Some(info),
        _ => None,
    })
    .await;
    let start_b: MatchStartInfo = recv_until(&mut client_b, |m| match m {
        ServerMsg::MatchStart(info) => Some(info),
        _ => None,
    })
    .await;

    assert_eq!(start_a.tank_count, 3);
    assert_eq!(start_a.your_slot, Some(0));
    assert_eq!(start_b.your_slot, Some(1));
    assert_eq!(start_a.seed, start_b.seed);
    assert_eq!(start_a.maze, start_b.maze);

    // 4. Both clients construct local deterministic Battle mirrors.
    let mut mirror_a = Battle::new_random_round_with_options(
        usize::from(start_a.tank_count),
        start_a.options,
        Some(start_a.maze),
        start_a.seed,
    )
    .expect("mirror_a init");
    let mut mirror_b = Battle::new_random_round_with_options(
        usize::from(start_b.tank_count),
        start_b.options,
        Some(start_b.maze),
        start_b.seed,
    )
    .expect("mirror_b init");

    // 5. Step 30 authoritative ticks with live client inputs and verify bit-identical checksum at tick 25.
    let mut verified_checksum_at_25 = false;
    let drive_a = encode_input_byte(TankInput {
        forward: true,
        left: true,
        fire: true,
        ..TankInput::default()
    });
    let drive_b = encode_input_byte(TankInput {
        forward: true,
        right: true,
        ..TankInput::default()
    });

    for expected_tick in 1..=30u64 {
        if expected_tick % 3 == 1 {
            send_msg(
                &mut client_a,
                &ClientMsg::InputTick {
                    tick: expected_tick,
                    input_byte: drive_a,
                    ping: None,
                    client_checksum: None,
                },
            )
            .await;
            send_msg(
                &mut client_b,
                &ClientMsg::InputTick {
                    tick: expected_tick,
                    input_byte: drive_b,
                    ping: None,
                    client_checksum: None,
                },
            )
            .await;
        }

        let frame_a: TickFrame = recv_until(&mut client_a, |m| match m {
            ServerMsg::TickBroadcast(f) => Some(f),
            _ => None,
        })
        .await;
        let frame_b: TickFrame = recv_until(&mut client_b, |m| match m {
            ServerMsg::TickBroadcast(f) => Some(f),
            _ => None,
        })
        .await;

        assert_eq!(frame_a.tick, expected_tick);
        assert_eq!(frame_b.tick, expected_tick);
        assert_eq!(frame_a.inputs, frame_b.inputs);
        assert_eq!(frame_a.inputs.len(), 3);

        let inputs_a: Vec<TankInput> = frame_a.inputs.iter().copied().map(decode_input_byte).collect();
        let inputs_b: Vec<TankInput> = frame_b.inputs.iter().copied().map(decode_input_byte).collect();
        mirror_a.step(&inputs_a).expect("mirror_a step");
        mirror_b.step(&inputs_b).expect("mirror_b step");

        if expected_tick == 25 {
            let server_hash = frame_a
                .server_checksum
                .expect("tick 25 must include server_checksum");
            assert_eq!(frame_b.server_checksum, Some(server_hash));
            assert_eq!(mirror_a.state_checksum(), server_hash);
            assert_eq!(mirror_b.state_checksum(), server_hash);
            verified_checksum_at_25 = true;
        } else {
            assert_eq!(frame_a.server_checksum, None);
        }
    }
    assert!(verified_checksum_at_25);

    // 6. Verify Ping/Pong RTT measurement.
    send_msg(
        &mut client_a,
        &ClientMsg::Ping {
            client_time_ms: 424242,
        },
    )
    .await;
    let (echoed_ms, server_tick) = recv_until(&mut client_a, |m| match m {
        ServerMsg::Pong {
            client_time_ms,
            server_tick,
        } => Some((client_time_ms, server_tick)),
        _ => None,
    })
    .await;
    assert_eq!(echoed_ms, 424242);
    assert!(server_tick >= 30);

    server.shutdown().await;
}

#[tokio::test]
async fn team_ping_isolation_across_teammates_opponents_and_spectator() {
    let server = start_server(ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        max_rooms: 8,
        tick_hz: 50,
        verbose: false,
        ..ServerConfig::default()
    })
    .await
    .expect("start_server failed");
    let url = server.ws_url();

    let mut team1_a = connect_client(&url).await;
    let mut team1_b = connect_client(&url).await;
    let mut team2_c = connect_client(&url).await;
    let mut spectator = connect_client(&url).await;

    for (ws, name, role, team) in [
        (&mut team1_a, "RedLead", SeatRole::Human, Some(1)),
        (&mut team1_b, "RedWing", SeatRole::BotBridge, Some(1)),
        (&mut team2_c, "BlueOpp", SeatRole::Human, Some(2)),
        (&mut spectator, "Observer", SeatRole::Spectator, None),
    ] {
        send_msg(
            ws,
            &ClientMsg::JoinRoom {
                room_id: "team-iso".into(),
                player_name: name.into(),
                role,
                preferred_team: team,
            },
        )
        .await;
        let _welcome = recv_until(ws, |m| match m {
            ServerMsg::Welcome { .. } => Some(()),
            _ => None,
        })
        .await;
    }

    // Team 1 lead starts match.
    send_msg(
        &mut team1_a,
        &ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(777) }),
    )
    .await;

    for ws in [&mut team1_a, &mut team1_b, &mut team2_c, &mut spectator] {
        let _start = recv_until(ws, |m| match m {
            ServerMsg::MatchStart(info) => Some(info),
            _ => None,
        })
        .await;
    }

    // Team 1 lead sends a Focus ping (deliberately spoofing sender=99, team=2 to test server sanitization!).
    let spoofed_ping = NetPing {
        sender: 99,
        team: 2,
        tick: 9999,
        kind: TeamPingKind::Focus { target: 2 },
        position: Point::new(150.5, 220.25),
    };
    send_msg(
        &mut team1_a,
        &ClientMsg::InputTick {
            tick: 1,
            input_byte: 0,
            ping: Some(spoofed_ping),
            client_checksum: None,
        },
    )
    .await;

    // Wait for Team 1 teammate to receive the Focus ping, and record the tick it arrived on.
    let mut teammate_received: Option<(u64, NetPing)> = None;
    for _ in 0..20 {
        let frame = recv_until(&mut team1_b, |m| match m {
            ServerMsg::TickBroadcast(f) => Some(f),
            _ => None,
        })
        .await;
        if let Some(p) = frame.pings.into_iter().next() {
            teammate_received = Some((frame.tick, p));
            break;
        }
    }
    let (ping_broadcast_tick, teammate_ping) =
        teammate_received.expect("team 1 teammate must receive team 1 Focus ping");
    assert_eq!(teammate_ping.sender, 0, "server must force authoritative sender slot");
    assert_eq!(teammate_ping.team, 1, "server must force authoritative team id");
    assert_eq!(teammate_ping.kind, TeamPingKind::Focus { target: 2 });

    // Verify Spectator receives the exact same ping on the same broadcast tick.
    let mut spec_received = None;
    for _ in 0..25 {
        let frame = recv_until(&mut spectator, |m| match m {
            ServerMsg::TickBroadcast(f) => Some(f),
            _ => None,
        })
        .await;
        if frame.tick == ping_broadcast_tick {
            spec_received = frame.pings.into_iter().next();
            break;
        }
    }
    assert_eq!(
        spec_received,
        Some(teammate_ping),
        "spectator must see all team pings"
    );

    // Verify Team 2 opponent NEVER sees Team 1's ping through at least ping_broadcast_tick + 2!
    let mut opp_saw_ping = false;
    loop {
        let frame = recv_until(&mut team2_c, |m| match m {
            ServerMsg::TickBroadcast(f) => Some(f),
            _ => None,
        })
        .await;
        if !frame.pings.is_empty() {
            opp_saw_ping = true;
        }
        if frame.tick >= ping_broadcast_tick + 2 {
            break;
        }
    }
    assert!(
        !opp_saw_ping,
        "team 2 opponent must NEVER receive team 1 tactical pings"
    );

    server.shutdown().await;
}

#[tokio::test]
async fn desync_self_healing_and_late_join_spectator_snapshot() {
    let server = start_server(ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        max_rooms: 8,
        tick_hz: 50,
        verbose: false,
        ..ServerConfig::default()
    })
    .await
    .expect("start_server failed");
    let url = server.ws_url();

    let mut client_a = connect_client(&url).await;
    let mut client_b = connect_client(&url).await;

    send_msg(
        &mut client_a,
        &ClientMsg::JoinRoom {
            room_id: "heal-room".into(),
            player_name: "HealerA".into(),
            role: SeatRole::Human,
            preferred_team: Some(1),
        },
    )
    .await;
    let _ = recv_until(&mut client_a, |m| matches!(m, ServerMsg::Welcome { .. }).then_some(())).await;

    send_msg(
        &mut client_b,
        &ClientMsg::JoinRoom {
            room_id: "heal-room".into(),
            player_name: "HealerB".into(),
            role: SeatRole::Human,
            preferred_team: Some(2),
        },
    )
    .await;
    let _ = recv_until(&mut client_b, |m| matches!(m, ServerMsg::Welcome { .. }).then_some(())).await;

    send_msg(
        &mut client_a,
        &ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(9001) }),
    )
    .await;
    let _start_a = recv_until(&mut client_a, |m| match m {
        ServerMsg::MatchStart(info) => Some(info),
        _ => None,
    })
    .await;
    let _start_b = recv_until(&mut client_b, |m| match m {
        ServerMsg::MatchStart(info) => Some(info),
        _ => None,
    })
    .await;

    // Wait until tick 3, then send a valid Team 1 ping + intentionally bogus checksum from Client A.
    let tick3 = recv_until(&mut client_a, |m| match m {
        ServerMsg::TickBroadcast(f) if f.tick >= 3 => Some(f.tick),
        _ => None,
    })
    .await;

    send_msg(
        &mut client_a,
        &ClientMsg::InputTick {
            tick: tick3,
            input_byte: 0,
            ping: Some(NetPing {
                sender: 0,
                team: 1,
                tick: tick3,
                kind: TeamPingKind::HoldLine,
                position: Point::new(80.0, 90.0),
            }),
            client_checksum: Some(0xDEAD_BEEF_CAFE_BABE),
        },
    )
    .await;

    // 1. Verify server automatically pushes a StateSnapshot to heal Client A.
    let (heal_tick, heal_bytes, heal_pings) = recv_until(&mut client_a, |m| match m {
        ServerMsg::StateSnapshot {
            tick,
            state_bytes,
            active_pings,
            ..
        } => Some((tick, state_bytes, active_pings)),
        _ => None,
    })
    .await;
    assert!(heal_tick >= tick3);
    assert!(
        heal_pings
            .iter()
            .any(|p| p.team == 1 && p.kind == TeamPingKind::HoldLine),
        "Team 1 player's healing snapshot should preserve Team 1 active pings"
    );

    let mut healed_battle =
        Battle::from_state_bytes(&heal_bytes).expect("healed battle decode failed");
    assert_eq!(healed_battle.tick(), heal_tick);

    // 2. Late-joining 3rd client (Spectator) connects mid-match and gets immediate MatchStart + StateSnapshot!
    let mut late_spec = connect_client(&url).await;
    send_msg(
        &mut late_spec,
        &ClientMsg::JoinRoom {
            room_id: "heal-room".into(),
            player_name: "LateSpec".into(),
            role: SeatRole::Spectator,
            preferred_team: None,
        },
    )
    .await;

    let spec_start = recv_until(&mut late_spec, |m| match m {
        ServerMsg::MatchStart(info) => Some(info),
        _ => None,
    })
    .await;
    assert_eq!(spec_start.your_slot, None);

    let (spec_snap_tick, spec_snap_bytes, spec_pings) = recv_until(&mut late_spec, |m| match m {
        ServerMsg::StateSnapshot {
            tick,
            state_bytes,
            active_pings,
            ..
        } => Some((tick, state_bytes, active_pings)),
        _ => None,
    })
    .await;
    assert!(spec_snap_tick >= heal_tick);
    assert!(
        spec_pings
            .iter()
            .any(|p| p.team == 1 && p.kind == TeamPingKind::HoldLine),
        "late spectator snapshot must include active pings"
    );

    let mut spec_battle =
        Battle::from_state_bytes(&spec_snap_bytes).expect("late spectator snapshot decode failed");
    assert_eq!(spec_battle.tick(), spec_snap_tick);

    // 3. Step BOTH restored Battles forward to tick 25 and confirm exact server_checksum match!
    loop {
        let frame = recv_until(&mut client_a, |m| match m {
            ServerMsg::TickBroadcast(f) => Some(f),
            _ => None,
        })
        .await;
        if frame.tick <= heal_tick {
            continue;
        }
        let inputs: Vec<TankInput> = frame.inputs.iter().copied().map(decode_input_byte).collect();
        healed_battle.step(&inputs).expect("healed step");
        if frame.tick == 25 {
            assert_eq!(
                Some(healed_battle.state_checksum()),
                frame.server_checksum,
                "healed battle must match server_checksum bit-for-bit at tick 25"
            );
            break;
        }
    }

    loop {
        let frame = recv_until(&mut late_spec, |m| match m {
            ServerMsg::TickBroadcast(f) => Some(f),
            _ => None,
        })
        .await;
        if frame.tick <= spec_snap_tick {
            continue;
        }
        let inputs: Vec<TankInput> = frame.inputs.iter().copied().map(decode_input_byte).collect();
        spec_battle.step(&inputs).expect("spec step");
        if frame.tick == 25 {
            assert_eq!(
                Some(spec_battle.state_checksum()),
                frame.server_checksum,
                "late-joined spectator battle must match server_checksum bit-for-bit at tick 25"
            );
            break;
        }
    }

    // 4. Verify RestartRound pushes a fresh round-2 snapshot to all connected clients.
    send_msg(
        &mut client_a,
        &ClientMsg::HostCommand(HostAction::RestartRound),
    )
    .await;
    let (new_round, restart_bytes) = recv_until(&mut late_spec, |m| match m {
        ServerMsg::StateSnapshot {
            round, state_bytes, ..
        } if round >= 2 => Some((round, state_bytes)),
        _ => None,
    })
    .await;
    let restarted = Battle::from_state_bytes(&restart_bytes).expect("restarted decode failed");
    assert_eq!(restarted.round_number(), new_round);

    server.shutdown().await;
}

#[tokio::test]
async fn solo_auto_laika_host_transfer_and_invalid_frame_resilience() {
    let server = start_server(ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        max_rooms: 4,
        tick_hz: 50,
        verbose: false,
        ..ServerConfig::default()
    })
    .await
    .expect("start_server failed");
    let url = server.ws_url();

    let mut host = connect_client(&url).await;
    // Send invalid binary and text frames BEFORE joining: server must return Error, never crash.
    host.send(Message::Binary(vec![0xFF, 0x00, 0x11]))
        .await
        .expect("send garbage binary");
    assert!(matches!(
        recv_msg(&mut host).await,
        ServerMsg::Error { code: 400, .. }
    ));

    host.send(Message::Text("hello".into()))
        .await
        .expect("send text frame");
    assert!(matches!(
        recv_msg(&mut host).await,
        ServerMsg::Error { code: 400, .. }
    ));

    // Join as solo human + 2nd player joins, then host leaves -> verify host transfer!
    send_msg(
        &mut host,
        &ClientMsg::JoinRoom {
            room_id: "solo-room".into(),
            player_name: "SoloHost".into(),
            role: SeatRole::Human,
            preferred_team: None,
        },
    )
    .await;
    let _ = recv_until(&mut host, |m| matches!(m, ServerMsg::Welcome { is_host: true, .. }).then_some(())).await;

    let mut second = connect_client(&url).await;
    send_msg(
        &mut second,
        &ClientMsg::JoinRoom {
            room_id: "solo-room".into(),
            player_name: "SecondPlayer".into(),
            role: SeatRole::Human,
            preferred_team: None,
        },
    )
    .await;
    let _ = recv_until(&mut second, |m| matches!(m, ServerMsg::Welcome { is_host: false, .. }).then_some(())).await;

    // Disconnect original host -> second must be promoted to host!
    drop(host);
    let promoted = recv_until(&mut second, |m| match m {
        ServerMsg::Welcome { is_host, .. } if is_host => Some(is_host),
        _ => None,
    })
    .await;
    assert!(promoted);

    // Now only 1 human remains in lobby; StartMatch must auto-add 1 Laika bot (tank_count == 2).
    send_msg(
        &mut second,
        &ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(1234) }),
    )
    .await;
    let start_info = recv_until(&mut second, |m| match m {
        ServerMsg::MatchStart(info) => Some(info),
        _ => None,
    })
    .await;
    assert_eq!(start_info.tank_count, 2);
    assert!(start_info.bot_names.iter().any(|n| n.starts_with("Laika-")));

    server.shutdown().await;
}

#[test]
fn headless_8p_and_16p_server_tick_performance_and_bandwidth() {
    for &(tank_count, laika_count) in &[(8usize, 4usize), (16usize, 8usize)] {
        let maze = MazeOptions::for_arena(tank_count);
        let mut options = BattleOptions::arena(tank_count);
        options.teams = [None; MAX_TANKS];

        let mut participants = Vec::with_capacity(tank_count);
        for idx in 0..tank_count {
            let team = Some(((idx % 2) + 1) as u8);
            options.teams[idx] = team;
            let is_laika = idx >= (tank_count - laika_count);
            let name = if is_laika {
                format!("Laika-{}", idx + 1)
            } else {
                format!("Player-{}", idx + 1)
            };
            participants.push((name, team, is_laika, (!is_laika).then_some(idx as u32 + 1)));
        }

        let mut active = ActiveMatch::new(20260816, maze, options, 0, participants)
            .expect("ActiveMatch::new failed");

        const BENCH_TICKS: usize = 100;
        let mut total_bytes: usize = 0;
        let mut max_bytes: usize = 0;
        let mut max_tick_us: u128 = 0;

        let start = Instant::now();
        for t in 0..BENCH_TICKS {
            // Feed realistic human inputs into non-Laika slots.
            for slot in 0..(tank_count - laika_count) {
                let byte = ((t + slot) % 16) as u8;
                active.set_client_input(slot, byte);
            }
            let t0 = Instant::now();
            let out = active.step_tick().expect("step_tick failed");
            let dt_us = t0.elapsed().as_micros();
            if dt_us > max_tick_us {
                max_tick_us = dt_us;
            }

            let encoded = ServerMsg::TickBroadcast(TickFrame {
                tick: out.tick,
                inputs: out.inputs,
                pings: out.raw_pings,
                server_checksum: out.server_checksum,
            })
            .encode();
            total_bytes += encoded.len();
            if encoded.len() > max_bytes {
                max_bytes = encoded.len();
            }
        }
        let elapsed = start.elapsed();
        let avg_ms = elapsed.as_secs_f64() * 1000.0 / BENCH_TICKS as f64;
        let avg_bytes = total_bytes as f64 / BENCH_TICKS as f64;
        let outbound_kbps = avg_bytes * 25.0 * (tank_count as f64) * 8.0 / 1000.0;

        eprintln!(
            "[bench {tank_count}P ({laika_count} Laika)] avg_tick={avg_ms:.3}ms (budget 40.0ms), max_tick={:.3}ms, avg_broadcast={avg_bytes:.1}B, max_broadcast={max_bytes}B, total_room_egress={outbound_kbps:.1} kbps",
            max_tick_us as f64 / 1000.0
        );

        assert!(
            avg_ms < 40.0,
            "{tank_count}P average tick latency {avg_ms:.3}ms exceeded 25Hz budget (40ms)!"
        );
        // Without pings, 8P frame is ~23B and 16P frame is ~31B; with occasional Laika pings average stays well under 128B.
        assert!(
            avg_bytes < 128.0,
            "{tank_count}P average TickBroadcast size {avg_bytes:.1}B unexpectedly large!"
        );
    }
}

// ============================================================================
// HTTP/1.1 REST API + Dual-Protocol + Delay Queue Integration Tests
// ============================================================================

struct RawHttpResponse {
    status: u16,
    headers: HashMap<String, String>,
    body: String,
}

async fn send_raw_http(addr: std::net::SocketAddr, request: &str) -> RawHttpResponse {
    let stream = timeout(Duration::from_secs(5), TcpStream::connect(addr))
        .await
        .expect("http connect timeout")
        .expect("http connect failed");

    let mut data = request.as_bytes();
    while !data.is_empty() {
        stream.writable().await.expect("http writable failed");
        match stream.try_write(data) {
            Ok(0) => panic!("http write returned 0"),
            Ok(n) => data = &data[n..],
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => panic!("http write failed: {e}"),
        }
    }

    let mut raw = Vec::new();
    let mut tmp = [0u8; 4096];
    timeout(Duration::from_secs(5), async {
        loop {
            stream.readable().await.expect("http readable failed");
            match stream.try_read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => raw.extend_from_slice(&tmp[..n]),
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => panic!("http read failed: {e}"),
            }
        }
    })
    .await
    .expect("http read timed out");

    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("missing CRLFCRLF in HTTP response");
    let head = std::str::from_utf8(&raw[..split]).expect("non-UTF-8 HTTP response headers");
    let body = String::from_utf8_lossy(&raw[split + 4..]).into_owned();

    let mut lines = head.split("\r\n");
    let status_line = lines.next().expect("missing HTTP status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("missing status code")
        .parse()
        .expect("invalid status code");

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    RawHttpResponse {
        status,
        headers,
        body,
    }
}

fn make_temp_data_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "tank_server_test_{label}_{}_{}_{}",
        std::process::id(),
        nanos,
        seq
    ));
    fs::create_dir_all(&dir).expect("create temp data dir");
    dir
}

#[tokio::test]
async fn http_api_serves_health_ladder_replays_and_cors_on_same_port_as_websocket() {
    let data_dir = make_temp_data_dir("dual_port");
    let replay_dir = data_dir.join("replays");
    fs::create_dir_all(&replay_dir).expect("create replay_dir");

    // Pre-populate a valid .ttrep file before server startup to verify disk discovery.
    let mut pre_replay = ArenaReplay::new(
        4242,
        2,
        MazeOptions::for_arena(2),
        vec!["AlphaBot".into(), "BetaBot".into()],
    );
    pre_replay.push_tick(&[
        TankInput {
            forward: true,
            ..TankInput::default()
        },
        TankInput {
            right: true,
            fire: true,
            ..TankInput::default()
        },
    ]);
    let pre_path = replay_dir.join("preexisting_match_01.ttrep");
    pre_replay
        .save_to_file(&pre_path)
        .expect("save pre-existing replay");

    let server = start_server(ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        max_rooms: 8,
        tick_hz: 100,
        verbose: false,
        data_dir: Some(data_dir.clone()),
        record_replays: true,
    })
    .await
    .expect("start_server failed");
    let addr = server.local_addr();
    let ws_url = server.ws_url();

    // 1. OPTIONS preflight CORS check (`OPTIONS *` and `OPTIONS /api/ladder`).
    for target in ["*", "/api/ladder"] {
        let opt = send_raw_http(
            addr,
            &format!("OPTIONS {target} HTTP/1.1\r\nHost: localhost\r\n\r\n"),
        )
        .await;
        assert_eq!(opt.status, 204);
        assert_eq!(
            opt.headers.get("access-control-allow-origin").map(String::as_str),
            Some("*")
        );
        assert_eq!(
            opt.headers.get("access-control-allow-methods").map(String::as_str),
            Some("GET, POST, OPTIONS")
        );
        assert_eq!(
            opt.headers.get("access-control-allow-headers").map(String::as_str),
            Some("Content-Type")
        );
    }

    // 2. GET /api/health before any WebSocket room exists.
    let health = send_raw_http(addr, "GET /api/health HTTP/1.1\r\nHost: localhost\r\n\r\n").await;
    assert_eq!(health.status, 200);
    assert_eq!(
        health
            .headers
            .get("access-control-allow-origin")
            .map(String::as_str),
        Some("*")
    );
    let health_json: serde_json::Value =
        serde_json::from_str(&health.body).expect("parse health JSON");
    assert_eq!(health_json["ok"], true);
    assert_eq!(health_json["rooms"], 0);
    assert_eq!(health_json["replays"], 1);

    // 3. Connect a WebSocket client on the EXACT same port and start a live match.
    let mut ws = connect_client(&ws_url).await;
    send_msg(
        &mut ws,
        &ClientMsg::JoinRoom {
            room_id: "dual-room".into(),
            player_name: "DualPlayer".into(),
            role: SeatRole::Human,
            preferred_team: None,
        },
    )
    .await;
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::Welcome { .. }).then_some(())).await;
    send_msg(
        &mut ws,
        &ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(1337) }),
    )
    .await;
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::MatchStart(_)).then_some(())).await;
    // Wait for at least 5 ticks so the auto-recorder accumulates frames.
    let _ = recv_until(&mut ws, |m| match m {
        ServerMsg::TickBroadcast(f) if f.tick >= 5 => Some(f.tick),
        _ => None,
    })
    .await;

    // Simultaneous HTTP health check while WebSocket room is actively ticking!
    let health_live =
        send_raw_http(addr, "GET /api/health HTTP/1.1\r\nHost: localhost\r\n\r\n").await;
    assert_eq!(health_live.status, 200);
    let health_live_json: serde_json::Value =
        serde_json::from_str(&health_live.body).expect("parse live health JSON");
    assert_eq!(health_live_json["rooms"], 1);

    // 4. GET /api/ladder (full + filtered by ?track=code-bot-ffa).
    let ladder_all =
        send_raw_http(addr, "GET /api/ladder HTTP/1.1\r\nHost: localhost\r\n\r\n").await;
    assert_eq!(ladder_all.status, 200);
    let snap_all: LadderSnapshot =
        serde_json::from_str(&ladder_all.body).expect("parse LadderSnapshot");
    assert!(snap_all.players.len() >= 4);

    let ladder_ffa = send_raw_http(
        addr,
        "GET /api/ladder?track=code-bot-ffa HTTP/1.1\r\nHost: localhost\r\n\r\n",
    )
    .await;
    assert_eq!(ladder_ffa.status, 200);
    let snap_ffa: LadderSnapshot =
        serde_json::from_str(&ladder_ffa.body).expect("parse filtered LadderSnapshot");
    assert!(!snap_ffa.players.is_empty());
    assert!(snap_ffa
        .players
        .iter()
        .all(|p| p.track == TrackId::CodeBotFfa));
    assert!(snap_ffa
        .recent_matches
        .iter()
        .all(|m| m.track == TrackId::CodeBotFfa));

    // 5. GET /api/replays & GET /api/replays/<id> for pre-existing replay.
    let replays_resp =
        send_raw_http(addr, "GET /api/replays HTTP/1.1\r\nHost: localhost\r\n\r\n").await;
    assert_eq!(replays_resp.status, 200);
    let summaries: Vec<ReplaySummary> =
        serde_json::from_str(&replays_resp.body).expect("parse ReplaySummary list");
    assert!(summaries.iter().any(|r| r.id == "preexisting_match_01"));

    let raw_rep = send_raw_http(
        addr,
        "GET /api/replays/preexisting_match_01 HTTP/1.1\r\nHost: localhost\r\n\r\n",
    )
    .await;
    assert_eq!(raw_rep.status, 200);
    assert_eq!(
        raw_rep.headers.get("content-type").map(String::as_str),
        Some("text/plain; charset=utf-8")
    );
    assert!(raw_rep.body.starts_with("TTREP_V1"));
    assert!(raw_rep.body.contains("bots=AlphaBot,BetaBot"));

    // 6. Strict path traversal rejection (400 Bad Request) & missing replay (404 Not Found).
    for bad_path in [
        "/api/replays/../ladder.json",
        "/api/replays/..%2Fladder",
        "/api/replays/a/b",
        "/api/replays/preexisting_match_01.ttrep",
    ] {
        let bad = send_raw_http(
            addr,
            &format!("GET {bad_path} HTTP/1.1\r\nHost: localhost\r\n\r\n"),
        )
        .await;
        assert_eq!(
            bad.status, 400,
            "path traversal / invalid id '{bad_path}' must return 400"
        );
        assert_eq!(
            bad.headers.get("access-control-allow-origin").map(String::as_str),
            Some("*")
        );
    }

    let missing = send_raw_http(
        addr,
        "GET /api/replays/nonexistent_replay_404 HTTP/1.1\r\nHost: localhost\r\n\r\n",
    )
    .await;
    assert_eq!(missing.status, 404);

    // 7. Disconnect WS client -> room closes and auto-persists its recorded .ttrep replay!
    drop(ws);
    let mut recorded_id: Option<String> = None;
    for _ in 0..40 {
        let resp =
            send_raw_http(addr, "GET /api/replays HTTP/1.1\r\nHost: localhost\r\n\r\n").await;
        let list: Vec<ReplaySummary> =
            serde_json::from_str(&resp.body).expect("parse replays after disconnect");
        if let Some(found) = list.first().filter(|r| r.id.starts_with("dual-room_r1_")) {
            recorded_id = Some(found.id.clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let rec_id = recorded_id.expect("auto-recorded room replay should appear newest-first on GET /api/replays");
    let rec_body = send_raw_http(
        addr,
        &format!("GET /api/replays/{rec_id} HTTP/1.1\r\nHost: localhost\r\n\r\n"),
    )
    .await;
    assert_eq!(rec_body.status, 200);
    assert!(rec_body.body.starts_with("TTREP_V1"));
    assert!(rec_body.body.contains("DualPlayer"));

    server.shutdown().await;
    let _ = fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn http_api_verify_replay_endpoint_handles_json_post() {
    let data_dir = make_temp_data_dir("verify_post");
    let server = start_server(ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        max_rooms: 4,
        tick_hz: 50,
        verbose: false,
        data_dir: Some(data_dir.clone()),
        record_replays: false,
    })
    .await
    .expect("start_server failed");
    let addr = server.local_addr();

    // 1. Valid JSON VerifyReplayRequest -> 200 OK with well-formed VerifyReplayResponse JSON.
    let sample_ttrep = "\
TTREP_V1\n\
seed=20260401\n\
tanks=2\n\
maze=10x8:1\n\
bots=BotA,BotB\n\
hex=01020102\n";
    let req_payload = VerifyReplayRequest {
        track: TrackId::CodeBotFfa,
        ttrep_text: sample_ttrep.to_string(),
        claimed_checksum: None,
        record_to_ladder: true,
        replay_name: Some("uploaded_match_01".to_string()),
    };
    let req_body = serde_json::to_string(&req_payload).expect("serialize VerifyReplayRequest");
    let raw_req = format!(
        "POST /api/verify-replay HTTP/1.1\r\n\
         Host: localhost\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         \r\n\
         {}",
        req_body.len(),
        req_body
    );
    let resp = send_raw_http(addr, &raw_req).await;
    assert_eq!(resp.status, 200);
    assert_eq!(
        resp.headers
            .get("access-control-allow-origin")
            .map(String::as_str),
        Some("*")
    );
    let parsed: VerifyReplayResponse =
        serde_json::from_str(&resp.body).expect("parse VerifyReplayResponse JSON");
    if parsed.verification.valid {
        assert!(parsed.recorded_match.is_some());
        let saved_id = parsed
            .replay_id
            .as_deref()
            .expect("valid recorded replay must return replay_id");
        let fetch = send_raw_http(
            addr,
            &format!("GET /api/replays/{saved_id} HTTP/1.1\r\nHost: localhost\r\n\r\n"),
        )
        .await;
        assert_eq!(fetch.status, 200);
        assert_eq!(fetch.body, sample_ttrep);
    } else {
        assert!(parsed.recorded_match.is_none());
        assert!(parsed.replay_id.is_none());
    }

    // 2. Deliberately invalid replay text -> 200 OK with valid=false and no ladder mutation.
    let bad_payload = VerifyReplayRequest {
        track: TrackId::CodeBotFfa,
        ttrep_text: "NOT_A_TTREP_FILE".to_string(),
        claimed_checksum: Some("deadbeef".to_string()),
        record_to_ladder: true,
        replay_name: None,
    };
    let bad_body = serde_json::to_string(&bad_payload).expect("serialize bad request");
    let bad_req = format!(
        "POST /api/verify-replay HTTP/1.1\r\n\
         Host: localhost\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         \r\n\
         {}",
        bad_body.len(),
        bad_body
    );
    let bad_resp = send_raw_http(addr, &bad_req).await;
    assert_eq!(bad_resp.status, 200);
    let bad_parsed: VerifyReplayResponse =
        serde_json::from_str(&bad_resp.body).expect("parse invalid VerifyReplayResponse JSON");
    assert!(!bad_parsed.verification.valid);
    assert!(bad_parsed.recorded_match.is_none());
    assert!(bad_parsed.replay_id.is_none());

    // 3. Malformed JSON -> 400 Bad Request cleanly.
    let malformed = "{not valid json";
    let malformed_req = format!(
        "POST /api/verify-replay HTTP/1.1\r\n\
         Host: localhost\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         \r\n\
         {}",
        malformed.len(),
        malformed
    );
    let malformed_resp = send_raw_http(addr, &malformed_req).await;
    assert_eq!(malformed_resp.status, 400);

    server.shutdown().await;
    let _ = fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn room_delay_ticks_buffers_inputs_cleanly() {
    // Part 1: Deterministic unit verification of exact 3-tick FIFO input delay on ActiveMatch.
    let maze = MazeOptions::for_arena(2);
    let options = BattleOptions::arena(2);
    let participants = vec![
        ("HumanA".to_string(), None, false, Some(1)),
        ("HumanB".to_string(), None, false, Some(2)),
    ];
    let mut active =
        ActiveMatch::new(20261204, maze, options, 3, participants).expect("ActiveMatch::new");
    assert_eq!(active.delay_ticks(), 3);

    let mut mirror = Battle::new_random_round_with_options(2, options, Some(maze), 20261204)
        .expect("mirror init");

    let fwd = encode_input_byte(TankInput {
        forward: true,
        ..TankInput::default()
    });
    let left_fire = encode_input_byte(TankInput {
        left: true,
        fire: true,
        ..TankInput::default()
    });

    // At tick 0, submit `fwd` for slot 0 -> must take effect at pre_tick=3 (output tick 4).
    active.set_client_input(0, fwd);

    for step_idx in 1..=25u64 {
        if step_idx == 2 {
            // At pre_tick=1 (after tick 1), submit `left_fire` -> must take effect at pre_tick=4 (output tick 5).
            active.set_client_input(0, left_fire);
        }
        let out = active.step_tick().expect("step_tick");
        assert_eq!(out.tick, step_idx);
        match step_idx {
            1..=3 => assert_eq!(
                out.inputs[0], 0,
                "tick {step_idx} must still have neutral input due to delay_ticks=3"
            ),
            4 => assert_eq!(
                out.inputs[0], fwd,
                "tick 4 must apply the input submitted at tick 0"
            ),
            5..=25 => assert_eq!(
                out.inputs[0], left_fire,
                "tick {step_idx} must apply and hold the input submitted at tick 1"
            ),
            _ => unreachable!(),
        }
        let decoded: Vec<TankInput> = out.inputs.iter().copied().map(decode_input_byte).collect();
        mirror.step(&decoded).expect("mirror step");
        if step_idx == 25 {
            assert_eq!(
                out.server_checksum,
                Some(mirror.state_checksum()),
                "delayed room must remain 100% deterministic with zero desync"
            );
        }
    }

    // Part 2: End-to-end WebSocket room configured with `delay_ticks = 3` stays bit-identical!
    let server = start_server(ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        max_rooms: 4,
        tick_hz: 100,
        verbose: false,
        ..ServerConfig::default()
    })
    .await
    .expect("start_server failed");
    let url = server.ws_url();

    let mut client = connect_client(&url).await;
    send_msg(
        &mut client,
        &ClientMsg::JoinRoom {
            room_id: "delay-room".into(),
            player_name: "DelayedHuman".into(),
            role: SeatRole::Human,
            preferred_team: None,
        },
    )
    .await;
    let _ = recv_until(&mut client, |m| matches!(m, ServerMsg::Welcome { .. }).then_some(())).await;

    let mut cfg = RoomConfig::default();
    cfg.delay_ticks = 3;
    send_msg(&mut client, &ClientMsg::HostCommand(HostAction::SetConfig(cfg))).await;
    let applied_delay = recv_until(&mut client, |m| match m {
        ServerMsg::LobbyUpdate { config, .. } if config.delay_ticks == 3 => Some(config.delay_ticks),
        _ => None,
    })
    .await;
    assert_eq!(applied_delay, 3);

    send_msg(
        &mut client,
        &ClientMsg::HostCommand(HostAction::StartMatch { seed: Some(8888) }),
    )
    .await;
    let start_info = recv_until(&mut client, |m| match m {
        ServerMsg::MatchStart(info) => Some(info),
        _ => None,
    })
    .await;

    let mut ws_mirror = Battle::new_random_round_with_options(
        usize::from(start_info.tank_count),
        start_info.options,
        Some(start_info.maze),
        start_info.seed,
    )
    .expect("ws_mirror init");

    // Send an input immediately; it will be buffered by 3 ticks and applied cleanly without desync.
    send_msg(
        &mut client,
        &ClientMsg::InputTick {
            tick: 1,
            input_byte: fwd,
            ping: None,
            client_checksum: None,
        },
    )
    .await;

    for expected_tick in 1..=25u64 {
        let frame = recv_until(&mut client, |m| match m {
            ServerMsg::TickBroadcast(f) => Some(f),
            _ => None,
        })
        .await;
        assert_eq!(frame.tick, expected_tick);
        let decoded: Vec<TankInput> = frame.inputs.iter().copied().map(decode_input_byte).collect();
        ws_mirror.step(&decoded).expect("ws_mirror step");
        if expected_tick == 25 {
            assert_eq!(
                frame.server_checksum,
                Some(ws_mirror.state_checksum()),
                "WebSocket room with delay_ticks=3 must match server_checksum at tick 25"
            );
        }
    }

    server.shutdown().await;
}
