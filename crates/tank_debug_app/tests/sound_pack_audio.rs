#![deny(unsafe_code)]

#[path = "../src/audio.rs"]
mod audio;

use audio::{SoundEvent as Event, SoundTracker};
use tank_core::special::{
    DEATHRAYWARMUPTIME, GATLINGBULLETS, GATLINGSPINSPEED, GATLING_FIRE_INTERVAL, HOMINGSTARTUPTIME,
    MINEDETONATETIME, REMOTELIFETIME,
};
use tank_core::{
    Battle, BattleSettings, Cell, EquipmentKind, Maze, TankInput, TankPose, WeaponKind,
};

fn battle(width: u32, height: u32, spawns: [(u32, u32, f64); 2]) -> Battle {
    let edges: Vec<_> = (0..height)
        .flat_map(|y| (1..width).map(move |x| (Cell::new(x - 1, y), Cell::new(x, y))))
        .collect();
    let maze = Maze::from_passages(width, height, &edges).unwrap();
    let poses = spawns
        .map(|(x, y, angle)| TankPose::new(maze.cell_center(Cell::new(x, y)).unwrap(), angle));
    Battle::new(maze, BattleSettings::default(), &poses).unwrap()
}

fn corridor() -> Battle {
    battle(64, 1, [(10, 0, 90.0), (62, 0, 90.0)])
}

fn tick(
    tracker: &mut SoundTracker,
    battle: &mut Battle,
    first: TankInput,
    second: TankInput,
) -> Vec<Event> {
    let before = battle.snapshot();
    battle.step(&[first, second]).unwrap();
    tracker.observe(&before, &battle.snapshot(), &[first, second])
}

fn fire() -> TankInput {
    TankInput {
        fire: true,
        ..TankInput::default()
    }
}

fn step(tracker: &mut SoundTracker, battle: &mut Battle, first: TankInput) -> Vec<Event> {
    tick(tracker, battle, first, TankInput::default())
}

#[test]
fn original_pack_when_exported() {
    let directory = audio::original_directory();
    if directory.exists() {
        audio::check_original_wavs(&directory).unwrap();
    }
}

#[test]
fn ordinary_fire_bounce_death_and_reset() {
    let mut battle = battle(8, 1, [(1, 0, 0.0), (6, 0, 90.0)]);
    let mut tracker = SoundTracker::default();
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::Bullet]);
    let mut cues = Vec::new();
    for _ in 0..15 {
        cues.extend(step(&mut tracker, &mut battle, fire()));
    }
    assert_eq!(cues, [Event::Bounce, Event::Explosion]);
    let before_reset = battle.snapshot();
    battle.restart_round().unwrap();
    let after_reset = battle.snapshot();
    assert_eq!(
        tracker.observe(&before_reset, &after_reset, &[]),
        [Event::Reset]
    );
    assert!(tracker.observe(&before_reset, &after_reset, &[]).is_empty());
}

#[test]
fn ordinary_expiry_does_not_hide_same_tick_fire() {
    let mut battle = battle(64, 2, [(10, 0, 90.0), (62, 1, 90.0)]);
    let mut tracker = SoundTracker::default();
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::Bullet]);
    for _ in 1..tank_core::bullet::BULLET_LIFETIME {
        assert!(step(&mut tracker, &mut battle, TankInput::default()).is_empty());
    }
    assert_eq!(
        step(&mut tracker, &mut battle, fire()),
        [Event::Poof, Event::Bullet]
    );
    assert_eq!(battle.snapshot().bullets().len(), 1);
}

#[test]
fn simultaneous_fire_reports_both_tanks_and_frame_is_deduplicated() {
    let mut battle = corridor();
    let mut tracker = SoundTracker::default();
    let before = battle.snapshot();
    battle.step(&[fire(), fire()]).unwrap();
    let after = battle.snapshot();
    assert_eq!(
        tracker.observe(&before, &after, &[fire(), fire()]),
        [Event::Bullet, Event::Bullet]
    );
    assert!(tracker
        .observe(&before, &after, &[fire(), fire()])
        .is_empty());
    assert!(tracker.observe(&after, &after, &[]).is_empty());
}

#[test]
fn laser_and_death_ray_charge_only_once() {
    let mut battle = corridor();
    let mut tracker = SoundTracker::default();
    assert!(battle.debug_set_weapon(0, WeaponKind::Laser));
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::Laser]);
    assert!(step(&mut tracker, &mut battle, fire()).is_empty());

    assert!(battle.debug_set_weapon(1, WeaponKind::DeathRay));
    assert_eq!(
        tick(&mut tracker, &mut battle, TankInput::default(), fire()),
        [Event::DeathRayCharge { owner: 1 }]
    );
    for _ in 1..DEATHRAYWARMUPTIME {
        let cues = step(&mut tracker, &mut battle, TankInput::default());
        assert!(!cues.iter().any(|cue| matches!(
            cue,
            Event::DeathRayFire { .. } | Event::DeathRayCharge { .. }
        )));
    }
    assert_eq!(
        step(&mut tracker, &mut battle, TankInput::default()),
        [Event::DeathRayFire { owner: 1 }]
    );
    assert!(step(&mut tracker, &mut battle, TankInput::default()).is_empty());
}

#[test]
fn frag_fire_burst_and_wall_hits() {
    let mut battle = corridor();
    let mut tracker = SoundTracker::default();
    assert!(battle.debug_set_weapon(0, WeaponKind::Frag));
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::FragFire]);
    assert!(step(&mut tracker, &mut battle, TankInput::default()).is_empty());
    assert_eq!(
        step(&mut tracker, &mut battle, fire()),
        [Event::FragDetonate]
    );
    let mut hits = 0;
    for _ in 0..65 {
        let cues = step(&mut tracker, &mut battle, TankInput::default());
        hits += cues
            .iter()
            .filter(|event| **event == Event::FragmentHit)
            .count();
        assert!(!cues.contains(&Event::FragDetonate));
    }
    assert!((1..=40).contains(&hits), "{hits} wall hits");
}

#[test]
fn gatling_spin_release_and_each_shot_follow_the_original_timing() {
    let mut battle = corridor();
    let mut tracker = SoundTracker::default();
    assert!(battle.debug_set_weapon(0, WeaponKind::Gatling));
    assert_eq!(
        step(&mut tracker, &mut battle, fire()),
        [Event::GatlingStart { owner: 0 }]
    );
    let mut shot_ticks = Vec::new();
    let last_shot = GATLINGSPINSPEED + GATLINGBULLETS * GATLING_FIRE_INTERVAL - 1;
    for age in 1..=last_shot + 6 {
        let mut cues = step(&mut tracker, &mut battle, fire());
        cues.retain(|event| *event != Event::Bounce);
        if age == GATLINGSPINSPEED - 1 {
            assert_eq!(cues, [Event::GatlingMotor { owner: 0 }]);
        } else if cues.contains(&Event::GatlingShot) {
            assert_eq!(cues, [Event::GatlingShot]);
            shot_ticks.push(age);
        } else {
            assert!(cues.is_empty());
        }
    }
    assert_eq!(shot_ticks.len(), GATLINGBULLETS as usize);
    assert_eq!(shot_ticks[0], GATLINGSPINSPEED + GATLING_FIRE_INTERVAL - 1);
    assert!(shot_ticks
        .windows(2)
        .all(|ticks| ticks[1] - ticks[0] == GATLING_FIRE_INTERVAL));
    assert_eq!(
        step(&mut tracker, &mut battle, TankInput::default()),
        [Event::GatlingStop {
            owner: 0,
            spin_ticks: 10
        }]
    );
    for _ in 0..45 {
        assert!(step(&mut tracker, &mut battle, TankInput::default())
            .iter()
            .all(|event| *event == Event::Bounce));
    }
}

#[test]
fn gatling_releases_during_spinup_even_without_a_projectile() {
    let mut battle = corridor();
    let mut tracker = SoundTracker::default();
    assert!(battle.debug_set_weapon(0, WeaponKind::Gatling));
    assert_eq!(
        step(&mut tracker, &mut battle, fire()),
        [Event::GatlingStart { owner: 0 }]
    );
    for _ in 0..4 {
        assert!(step(&mut tracker, &mut battle, fire()).is_empty());
    }
    assert_eq!(
        step(&mut tracker, &mut battle, TankInput::default()),
        [Event::GatlingStop {
            owner: 0,
            spin_ticks: 4
        }]
    );
    assert!(battle.snapshot().projectiles().is_empty());
    for _ in 0..45 {
        assert!(step(&mut tracker, &mut battle, TankInput::default()).is_empty());
    }
    assert!(battle.debug_set_weapon(0, WeaponKind::Gatling));
    assert_eq!(
        step(&mut tracker, &mut battle, fire()),
        [Event::GatlingStart { owner: 0 }]
    );
}

#[test]
fn homing_lock_and_distance_ping_follow_startup() {
    let mut battle = corridor();
    let mut tracker = SoundTracker::default();
    assert!(battle.debug_set_weapon(0, WeaponKind::Homing));
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::HomingFire]);
    for _ in 0..HOMINGSTARTUPTIME {
        assert!(step(&mut tracker, &mut battle, TankInput::default()).is_empty());
    }
    assert_eq!(
        step(&mut tracker, &mut battle, TankInput::default()),
        [Event::HomingLock]
    );
    let cues: Vec<_> = (0..35)
        .flat_map(|_| step(&mut tracker, &mut battle, TankInput::default()))
        .collect();
    assert!(cues.contains(&Event::HomingPing));
    assert!(!cues.contains(&Event::HomingFire));
}

#[test]
fn remote_signal_follows_original_outgoing_pulse() {
    let mut battle = corridor();
    let mut tracker = SoundTracker::default();
    assert!(battle.debug_set_weapon(0, WeaponKind::RcMissile));
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::RemoteFire]);
    let ages: Vec<_> = (1..=45)
        .filter(|_| {
            step(&mut tracker, &mut battle, TankInput::default()).contains(&Event::RemoteSignal)
        })
        .collect();
    assert_eq!(ages, [3, 41]);
    assert!(step(&mut tracker, &mut battle, fire()).is_empty());
}

#[test]
fn remote_turn_wall_reflection_and_expiry_are_observed() {
    let mut battle = battle(64, 2, [(10, 0, 90.0), (62, 1, 90.0)]);
    let mut tracker = SoundTracker::default();
    assert!(battle.debug_set_weapon(0, WeaponKind::RcMissile));
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::RemoteFire]);
    let mut bounced = false;
    for age in 1..=REMOTELIFETIME {
        let input = TankInput {
            right: age <= 2,
            ..TankInput::default()
        };
        let cues = step(&mut tracker, &mut battle, input);
        bounced |= cues.contains(&Event::Bounce);
        assert_eq!(
            battle.snapshot().projectiles().is_empty(),
            age == REMOTELIFETIME,
            "age {age}"
        );
        assert_eq!(
            cues.contains(&Event::Poof),
            age == REMOTELIFETIME,
            "age {age}: {cues:?}"
        );
    }
    assert!(bounced);
}

#[test]
fn shield_expansion_contacts_and_removal_are_silent_as_in_the_swf() {
    let mut battle = battle(8, 1, [(0, 0, 90.0), (5, 0, 90.0)]);
    let mut tracker = SoundTracker::default();
    let idle = TankInput::default();
    assert!(battle.set_equipment(1, Some(EquipmentKind::Shield)));
    for _ in 0..35 {
        assert!(step(&mut tracker, &mut battle, idle).is_empty());
    }
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::Bullet]);
    assert!(step(&mut tracker, &mut battle, idle).is_empty());
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::Bullet]);
    let mut observed_impacts = 0;
    for _ in 0..64 {
        let cues = step(&mut tracker, &mut battle, idle);
        if let Some(tank_core::EquipmentSnapshot::Shield { impacts, .. }) =
            battle.snapshot().equipment().first()
        {
            observed_impacts = impacts.iter().flatten().count();
        }
        assert!(cues.is_empty(), "tick {}: {cues:?}", battle.tick());
    }
    assert_eq!(observed_impacts, 2);
    assert!(battle.snapshot().equipment().is_empty());
}

#[test]
fn toro_charge_is_silent_and_first_wall_collision_uses_the_burst() {
    let mut battle = battle(8, 1, [(0, 0, 270.0), (6, 0, 90.0)]);
    let mut tracker = SoundTracker::default();
    assert!(battle.set_equipment(0, Some(EquipmentKind::ElToro)));
    assert!(step(&mut tracker, &mut battle, fire()).is_empty());
    let cues: Vec<_> = (0..30)
        .flat_map(|_| step(&mut tracker, &mut battle, TankInput::default()))
        .collect();
    assert_eq!(cues, [Event::ToroImpact]);
}

#[test]
fn toro_deflecting_a_projectile_uses_the_original_bounce() {
    let mut battle = battle(8, 1, [(2, 0, 90.0), (4, 0, 270.0)]);
    let mut tracker = SoundTracker::default();
    assert!(battle.set_equipment(1, Some(EquipmentKind::ElToro)));
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::Bullet]);
    let cues: Vec<_> = (0..20)
        .flat_map(|_| step(&mut tracker, &mut battle, TankInput::default()))
        .collect();
    assert_eq!(cues, [Event::Bounce]);
}

#[test]
fn mine_lands_activates_arms_and_detonates_on_the_countdown_edge() {
    let mut battle = battle(64, 1, [(10, 0, 90.0), (8, 0, 90.0)]);
    let mut tracker = SoundTracker::default();
    let idle = TankInput::default();
    assert!(battle.debug_set_weapon(0, WeaponKind::Mine));
    assert_eq!(step(&mut tracker, &mut battle, fire()), [Event::MineDeploy]);
    let mut cues = Vec::new();
    for _ in 0..30 {
        cues.extend(step(&mut tracker, &mut battle, idle));
    }
    assert_eq!(cues, [Event::MineLand, Event::MineActivate, Event::MineArm]);
    let drive = TankInput {
        forward: true,
        ..idle
    };
    let mut countdown_tick = None;
    let mut detonate_tick = None;
    for _ in 0..45 {
        for event in step(&mut tracker, &mut battle, drive) {
            match event {
                Event::MineArm => panic!("mine arm repeated"),
                Event::MineCountdown => {
                    assert!(countdown_tick.replace(battle.tick()).is_none())
                }
                Event::MineDetonate => assert!(detonate_tick.replace(battle.tick()).is_none()),
                _ => {}
            }
        }
    }
    assert_eq!(
        detonate_tick.unwrap() - countdown_tick.unwrap(),
        u64::from(MINEDETONATETIME - 1)
    );
}

#[test]
fn crate_spawn_landing_and_pickup_have_separate_edges() {
    let mut battle = corridor();
    let mut tracker = SoundTracker::default();
    battle.set_enabled_specials(&[WeaponKind::Laser]);
    let before_spawn = battle.snapshot();
    assert!(battle.debug_spawn_crate());
    battle.step(&[TankInput::default(); 2]).unwrap();
    let after_spawn = battle.snapshot();
    assert_eq!(
        tracker.observe(&before_spawn, &after_spawn, &[TankInput::default(); 2]),
        [Event::CrateSpawn]
    );
    let position = after_spawn.crates()[0].position;
    let mut cues = Vec::new();
    for _ in 0..40 {
        cues.extend(step(&mut tracker, &mut battle, TankInput::default()));
    }
    assert_eq!(cues, [Event::CrateLand]);
    let mut found = false;
    for _ in 0..640 {
        let drive = TankInput {
            forward: true,
            ..TankInput::default()
        };
        let cues = step(&mut tracker, &mut battle, drive);
        if !battle
            .snapshot()
            .crates()
            .iter()
            .any(|item| item.position == position)
        {
            assert_eq!(cues, [Event::CratePickup]);
            found = true;
            break;
        }
    }
    assert!(found);
}
