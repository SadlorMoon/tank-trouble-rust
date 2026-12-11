//! 经典 4399 基线（472387e）。失败表示物理行为改变；未经用户同意严禁改测试常量。
use tank_core::{
    Battle, BattleOptions, EquipmentKind, MazeOptions, TankInput, TtrepReplay, WeaponKind,
};

#[test]
fn shipped_replay_fingerprints() {
    let cases: &[(&[u8], u32, u32, u64, u64)] = &[
        (
            include_bytes!("../../../sample_replays/01_master_vs_laika.ttrep"),
            104,
            208,
            12799487309211765120,
            14531835265131874836,
        ),
        (
            include_bytes!("../../../sample_replays/02_three_way_melee.ttrep"),
            114,
            229,
            12948133718419507023,
            17386582659767494827,
        ),
        (
            include_bytes!("../../../sample_replays/03_special_weapons_clash.ttrep"),
            290,
            581,
            3863331784477139200,
            1966473286283254810,
        ),
    ];
    let mut values = Vec::new();
    for &(raw, mid, end, _, _) in cases {
        let replay = TtrepReplay::decode(raw).unwrap();
        assert_eq!(replay.total_ticks, end);
        let mut battle = replay.build_battle().unwrap();
        let (mut inputs, mut hits) = (vec![], vec![]);
        let mut midpoint = 0;
        for i in 0..end {
            assert!(replay.step_replay_tick(&mut battle, i, &mut inputs, &mut hits));
            if i + 1 == mid {
                midpoint = battle.state_checksum();
            }
        }
        values.push((midpoint, battle.state_checksum()));
    }
    assert_eq!(values, cases.iter().map(|c| (c.3, c.4)).collect::<Vec<_>>());
}

#[test]
fn two_classic_arsenals_have_fixed_physics() {
    use WeaponKind::*;
    // One ordinary cannon, seven special weapons, both equipment types. Equip before stepping,
    // then drive only five real input bits; the two games do not use debug spawns or aim assistance.
    let cases = [
        (
            4399,
            [Bullet, Laser, Frag, Gatling, Mine],
            14918542086448641386u64,
            17440802968021197860u64,
        ),
        (
            78,
            [Bullet, Homing, RcMissile, DeathRay, Bullet],
            9860045887061178257,
            2120903885480239760,
        ),
    ];
    let mut values = Vec::new();
    let mut fired = Vec::new();
    let mut charged = false;
    for (seed, arms, _, _) in cases {
        let mut battle = Battle::new_configured_round(
            5,
            BattleOptions::default(),
            Some(MazeOptions {
                width: 11,
                height: 8,
                open_dead_ends: true,
            }),
            seed,
            false,
            false,
        )
        .unwrap();
        for (slot, arm) in arms.into_iter().enumerate() {
            assert!(battle.debug_set_weapon(slot, arm));
        }
        assert!(battle.set_equipment(0, Some(EquipmentKind::ElToro)));
        assert!(battle.set_equipment(1, Some(EquipmentKind::Shield)));
        let mut mid = 0;
        for tick in 0..160 {
            let inputs: [_; 5] = std::array::from_fn(|i| TankInput {
                forward: tick % 37 < 17,
                left: (tick + i) % 29 < 4,
                right: (tick + i) % 31 < 3,
                fire: tick < 30 || tick % 9 == 1,
                ..TankInput::default()
            });
            battle.step(&inputs).unwrap();
            for event in battle.last_events() {
                match event {
                    tank_core::SimEvent::WeaponFired { weapon, .. } if !fired.contains(weapon) => {
                        fired.push(*weapon)
                    }
                    tank_core::SimEvent::ToroChargeStart { .. } => charged = true,
                    _ => {}
                }
            }
            if tick == 17 {
                mid = battle.state_checksum();
            }
        }
        values.push((mid, battle.state_checksum()));
    }
    for weapon in [
        Bullet, Laser, Frag, Gatling, Homing, RcMissile, DeathRay, Mine,
    ] {
        assert!(
            fired.contains(&weapon),
            "no actual fire for {weapon:?}: {fired:?}"
        );
    }
    assert!(charged, "expected an actual El Toro charge");
    assert_eq!(values, cases.map(|c| (c.2, c.3)));
}

/// Captured from the unmodified f192d2a parent, no forced kills/crates or debug actions.
/// Failure is a physics/serialization change: NEVER replace these constants without user approval.
#[test]
fn two_natural_rounds_first_wave_restart_and_next_round_full_state() {
    let mut b=Battle::new_configured_round(2,BattleOptions::default(),None,4399,false,false).unwrap();
    let mut records=Vec::new();
    for t in 0..866 {
        let inputs:[_;2]=std::array::from_fn(|i| TankInput {
            forward:t>=650 && (t+i*3)%33<13, right:t>=650 && (t+i)%23<7,
            fire:t>=650 && (t+i*3)%11==0,..TankInput::default()
        });
        let before=b.round_number();
        b.step(&inputs).unwrap();
        let first=records.is_empty() && b.last_events().iter().any(|e| matches!(e,tank_core::SimEvent::CrateSpawned{..}));
        let restarted=b.round_number()!=before;
        if first || restarted || t==865 {
            let hash=b.to_state_bytes().iter().fold(0xcbf29ce484222325u64,|v,b|(v^u64::from(*b)).wrapping_mul(0x100000001b3));
            records.push((b.tick(),b.round_number(),b.state_checksum(),hash));
        }
    }
    assert_eq!(records,[
      (541,1,12679787428093889157,16183132703997805377),
      (826,2,3691517806812857582,8146415695933361563),
      (866,2,8201829445909933662,1414948153111059067)
    ]);
}
