use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tank_core::{
    Battle, BattleOptions, MazeOptions, Point, TankInput, TeamPingKind, MAX_TANKS,
};
use tank_net::{
    decode_input_byte, encode_input_byte, ClientMsg, HostAction, MatchStartInfo, NetPing,
    SeatRole, ServerMsg, TickFrame,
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
