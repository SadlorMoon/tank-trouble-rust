use std::time::Instant;

use tank_ai::{LaikaBot, WorldThreats};
use tank_core::{
    Battle, BattleSettings, EquipmentKind, MazeOptions, Point, RenderSnapshot, TankInput,
    WeaponKind,
};

const NEUTRAL: TankInput = TankInput {
    forward: false,
    backward: false,
    left: false,
    right: false,
    fire: false,
};

fn assert_point_bits(label: &str, a: Point, b: Point) {
    assert_eq!(
        a.x.to_bits(),
        b.x.to_bits(),
        "{label}: x bits diverged ({} vs {})",
        a.x,
        b.x
    );
    assert_eq!(
        a.y.to_bits(),
        b.y.to_bits(),
        "{label}: y bits diverged ({} vs {})",
        a.y,
        b.y
    );
}

fn assert_snapshot_bit_exact(a: &RenderSnapshot, b: &RenderSnapshot) {
    assert_eq!(a.tick(), b.tick(), "tick mismatch");
    assert_eq!(a.round_number(), b.round_number(), "round_number mismatch");
    assert_eq!(a.phase(), b.phase(), "phase mismatch");
    assert_eq!(a.tanks().len(), b.tanks().len(), "tank count mismatch");
    for (ta, tb) in a.tanks().iter().zip(b.tanks().iter()) {
        assert_eq!(ta.id, tb.id);
        assert_eq!(ta.alive, tb.alive, "tank {} alive mismatch", ta.id);
        assert_eq!(ta.score, tb.score, "tank {} score mismatch", ta.id);
        assert_eq!(ta.weapon, tb.weapon, "tank {} weapon mismatch", ta.id);
        assert_eq!(ta.live_bullets, tb.live_bullets);
        assert_eq!(ta.mines_left, tb.mines_left);
        assert_eq!(ta.control_locked, tb.control_locked);
        assert_point_bits("tank.position", ta.pose.position, tb.pose.position);
        assert_eq!(
            ta.pose.angle_deg.to_bits(),
            tb.pose.angle_deg.to_bits(),
            "tank {} angle bits diverged",
            ta.id
        );
    }
    assert_eq!(a.bullets().len(), b.bullets().len(), "bullet count mismatch");
    for (ba, bb) in a.bullets().iter().zip(b.bullets().iter()) {
        assert_eq!(ba.owner, bb.owner);
        assert_point_bits("bullet.position", ba.position, bb.position);
        assert_point_bits("bullet.velocity", ba.velocity, bb.velocity);
    }
    assert_eq!(
        a.projectiles().len(),
        b.projectiles().len(),
        "projectile count mismatch"
    );
    for (pa, pb) in a.projectiles().iter().zip(b.projectiles().iter()) {
        assert_eq!(pa.owner, pb.owner);
        assert_eq!(pa.kind, pb.kind);
        assert_point_bits("projectile.position", pa.position, pb.position);
        assert_point_bits("projectile.velocity", pa.velocity, pb.velocity);
        assert_eq!(pa.opacity.to_bits(), pb.opacity.to_bits());
    }
    assert_eq!(a.mines().len(), b.mines().len(), "mine count mismatch");
    for (ma, mb) in a.mines().iter().zip(b.mines().iter()) {
        assert_eq!(ma.owner, mb.owner);
        assert_eq!(ma.armed, mb.armed);
        assert_eq!(ma.settled, mb.settled);
        assert_point_bits("mine.position", ma.position, mb.position);
    }
    assert_eq!(a.lasers().len(), b.lasers().len());
    assert_eq!(a.death_rays().len(), b.death_rays().len());
    assert_eq!(a.equipment().len(), b.equipment().len());
}

fn scripted_player(tick: usize, phase_offset: usize) -> TankInput {
    let t = tick + phase_offset;
    TankInput {
        forward: (t / 18) % 3 != 2,
        backward: (t / 18) % 6 == 5,
        left: (t / 11) % 4 == 0,
        right: (t / 11) % 4 == 2,
        fire: t % 29 == 7,
    }
}

#[test]
fn classic_1p_vs_laika_deterministic_300_ticks() {
    let run = || {
        let settings = BattleSettings::default();
        let options = MazeOptions {
            width: 6,
            height: 5,
            open_dead_ends: false,
        };
        let mut battle = Battle::new_random_round(2, settings, Some(options), 0x4399_0001).unwrap();
        battle.set_enabled_specials(&WeaponKind::IMPLEMENTED_SPECIALS);
        let mut bot = LaikaBot::new(1, settings).with_round_start_seed(4399);
        let mut bot_inputs = Vec::with_capacity(300);
        for tick in 0..300 {
            if tick % 95 == 40 && !battle.snapshot().frozen() {
                let _ = battle.debug_spawn_crate();
            }
            let p1 = scripted_player(tick, 0);
            let ai = bot.decide(&battle);
            bot_inputs.push(ai);
            battle.step(&[p1, ai]).unwrap();
        }
        (bot_inputs, battle.snapshot(), battle.scores().to_vec())
    };

    let (inputs_a, snap_a, scores_a) = run();
    let (inputs_b, snap_b, scores_b) = run();
    assert_eq!(inputs_a, inputs_b, "1P vs Laika inputs must be bit-identical");
    assert_eq!(scores_a, scores_b, "1P vs Laika scores must be identical");
    assert_snapshot_bit_exact(&snap_a, &snap_b);
    assert!(
        inputs_a.iter().any(|&i| i != NEUTRAL),
        "Laika must actively move or fire during the 300-tick match"
    );
}

#[test]
fn classic_2p_plus_laika_deterministic_300_ticks() {
    let run = || {
        let settings = BattleSettings::default();
        let options = MazeOptions {
            width: 7,
            height: 5,
            open_dead_ends: false,
        };
        let mut battle = Battle::new_random_round(3, settings, Some(options), 0x4399_0002).unwrap();
        battle.set_enabled_specials(&WeaponKind::IMPLEMENTED_SPECIALS);
        let mut bot = LaikaBot::new(2, settings).with_round_start_seed(4399);
        let mut bot_inputs = Vec::with_capacity(300);
        for tick in 0..300 {
            if tick % 80 == 30 && !battle.snapshot().frozen() {
                let _ = battle.debug_spawn_crate();
            }
            let p1 = scripted_player(tick, 0);
            let p2 = scripted_player(tick, 13);
            let ai = bot.decide(&battle);
            bot_inputs.push(ai);
            battle.step(&[p1, p2, ai]).unwrap();
        }
        (bot_inputs, battle.snapshot(), battle.scores().to_vec())
    };

    let (inputs_a, snap_a, scores_a) = run();
    let (inputs_b, snap_b, scores_b) = run();
    assert_eq!(inputs_a, inputs_b, "2P + Laika inputs must be bit-identical");
    assert_eq!(scores_a, scores_b, "2P + Laika scores must be identical");
    assert_snapshot_bit_exact(&snap_a, &snap_b);
    assert!(
        inputs_a.iter().any(|&i| i != NEUTRAL),
        "Laika must actively participate during the 300-tick 3-tank match"
    );
}

#[test]
fn classic_all_7_weapons_plus_shield_and_toro_deterministic() {
    // 4399 v4.0 classic arsenal: Bullet + all 7 special weapons, plus Shield and ElToro.
    // Note: in 4399 rules, ElToro is equipped on Bullet-weapon tanks, while Shield pairs with any weapon.
    let scenarios: [(WeaponKind, Option<EquipmentKind>, Option<EquipmentKind>); 9] = [
        (WeaponKind::Bullet, None, None),
        (WeaponKind::Laser, Some(EquipmentKind::Shield), None),
        (WeaponKind::Frag, None, Some(EquipmentKind::Shield)),
        (WeaponKind::Gatling, Some(EquipmentKind::Shield), None),
        (WeaponKind::Homing, None, Some(EquipmentKind::Shield)),
        (WeaponKind::RcMissile, None, None),
        (WeaponKind::DeathRay, Some(EquipmentKind::Shield), None),
        (WeaponKind::Mine, None, Some(EquipmentKind::Shield)),
        (
            WeaponKind::Bullet,
            Some(EquipmentKind::ElToro),
            Some(EquipmentKind::Shield),
        ),
    ];

    for (idx, &(weapon, eq0, eq1)) in scenarios.iter().enumerate() {
        let run_loadout = || {
            let settings = BattleSettings::default();
            let options = MazeOptions {
                width: 6,
                height: 4,
                open_dead_ends: false,
            };
            let seed = 0x4399_1000 + idx as u64;
            let mut battle = Battle::new_random_round(2, settings, Some(options), seed).unwrap();
            battle.set_enabled_specials(&[]);
            assert!(battle.debug_set_weapon(0, weapon));
            assert!(battle.debug_set_weapon(1, weapon));
            if eq0.is_some() {
                assert!(battle.set_equipment(0, eq0));
            }
            if eq1.is_some() {
                assert!(battle.set_equipment(1, eq1));
            }
            let mut bots = [
                LaikaBot::new(0, settings).with_round_start_seed(seed),
                LaikaBot::new(1, settings).with_round_start_seed(seed),
            ];
            let mut world = WorldThreats::new();
            let mut history = Vec::with_capacity(120);
            for _ in 0..120 {
                let snap = battle.snapshot();
                world.update(battle.maze(), &snap);
                let i0 = bots[0].decide_snapshot_with_threats(battle.maze(), &snap, &world);
                let i1 = bots[1].decide_snapshot_with_threats(battle.maze(), &snap, &world);
                history.push([i0, i1]);
                battle.step(&[i0, i1]).unwrap();
            }
            (history, battle.snapshot())
        };

        let (hist_a, snap_a) = run_loadout();
        let (hist_b, snap_b) = run_loadout();
        assert_eq!(
            hist_a, hist_b,
            "scenario {idx} ({weapon:?}, {eq0:?}, {eq1:?}) inputs diverged"
        );
        assert_snapshot_bit_exact(&snap_a, &snap_b);
    }
}

#[test]
fn world_threats_matches_independent_laika_bit_exact() {
    let settings = BattleSettings::default();
    let options = MazeOptions {
        width: 7,
        height: 5,
        open_dead_ends: false,
    };
    let seed = 0x4399_9001;

    let mut battle_indep = Battle::new_random_round(3, settings, Some(options), seed).unwrap();
    battle_indep.set_enabled_specials(&WeaponKind::IMPLEMENTED_SPECIALS);
    assert!(battle_indep.debug_spawn_crate());

    let mut battle_shared = Battle::new_random_round(3, settings, Some(options), seed).unwrap();
    battle_shared.set_enabled_specials(&WeaponKind::IMPLEMENTED_SPECIALS);
    assert!(battle_shared.debug_spawn_crate());

    let mut bots_indep = [0, 1, 2].map(|id| LaikaBot::new(id, settings).with_round_start_seed(9001));
    let mut bots_shared = [0, 1, 2].map(|id| LaikaBot::new(id, settings).with_round_start_seed(9001));

    let mut saw_projectiles = false;
    for tick in 0..200 {
        if tick % 60 == 25 {
            if !battle_indep.snapshot().frozen() {
                let _ = battle_indep.debug_spawn_crate();
            }
            if !battle_shared.snapshot().frozen() {
                let _ = battle_shared.debug_spawn_crate();
            }
        }

        let indep_inputs = [
            bots_indep[0].decide(&battle_indep),
            bots_indep[1].decide(&battle_indep),
            bots_indep[2].decide(&battle_indep),
        ];

        let snap_shared = battle_shared.snapshot();
        saw_projectiles |=
            !snap_shared.bullets().is_empty() || !snap_shared.projectiles().is_empty();
        let threats = WorldThreats::analyze(battle_shared.maze(), &snap_shared);
        let shared_inputs = [
            bots_shared[0].decide_with_threats(&battle_shared, &threats),
            bots_shared[1].decide_with_threats(&battle_shared, &threats),
            bots_shared[2].decide_with_threats(&battle_shared, &threats),
        ];

        assert_eq!(
            indep_inputs, shared_inputs,
            "tick {tick}: WorldThreats decisions diverged from independent LaikaBot::decide"
        );
        // Same-tick idempotency check via decide_snapshot_with_threats.
        for id in 0..3 {
            assert_eq!(
                bots_shared[id].decide_snapshot_with_threats(
                    battle_shared.maze(),
                    &snap_shared,
                    &threats
                ),
                shared_inputs[id]
            );
        }

        battle_indep.step(&indep_inputs).unwrap();
        battle_shared.step(&shared_inputs).unwrap();
    }

    assert!(
        saw_projectiles,
        "test must exercise live bullets/projectiles under WorldThreats"
    );
    assert_eq!(battle_indep.scores(), battle_shared.scores());
    assert_snapshot_bit_exact(&battle_indep.snapshot(), &battle_shared.snapshot());
}

#[test]
fn laika_throughput_sanity() {
    let settings = BattleSettings::default();
    let options = MazeOptions {
        width: 7,
        height: 5,
        open_dead_ends: false,
    };
    let seed = 0x4399_BEEF;
    let ticks = 300usize;

    let mut battle = Battle::new_random_round(3, settings, Some(options), seed).unwrap();
    battle.set_enabled_specials(&WeaponKind::IMPLEMENTED_SPECIALS);
    let _ = battle.debug_spawn_crate();
    let mut bots = [0, 1, 2].map(|id| LaikaBot::new(id, settings).with_round_start_seed(seed));
    let mut world = WorldThreats::new();

    let mut ai_total_ns: u128 = 0;
    for tick in 0..ticks {
        if tick % 75 == 30 && !battle.snapshot().frozen() {
            let _ = battle.debug_spawn_crate();
        }
        let snap = battle.snapshot();
        let maze = battle.maze();
        let t0 = Instant::now();
        world.update(maze, &snap);
        let inputs = [
            bots[0].input_with_world(maze, &snap, &world),
            bots[1].input_with_world(maze, &snap, &world),
            bots[2].input_with_world(maze, &snap, &world),
        ];
        ai_total_ns += t0.elapsed().as_nanos();
        battle.step(&inputs).unwrap();
    }

    let us_per_tick = (ai_total_ns as f64) / (ticks as f64 * 1000.0);
    let us_per_bot_tick = us_per_tick / 3.0;
    println!(
        "[laika_throughput_sanity] 3-Laika FFA ({ticks} ticks, WorldThreats): total={:.2} ms, {:.2} us/tick ({:.2} us/bot/tick)",
        ai_total_ns as f64 / 1_000_000.0,
        us_per_tick,
        us_per_bot_tick,
    );
    assert!(
        us_per_tick < 50_000.0,
        "3-Laika FFA took unreasonably long: {us_per_tick:.2} us/tick"
    );
}
