//! Headless duel trace consumed by tools/parity/duel_parity.mjs. One JSON object per line.

use std::error::Error;
use std::io::{self, Write};

use tank_ai::LaikaBot;
use tank_core::bullet::BULLET_MUZZLE_OFFSET;
use tank_core::math::direction_from_angle_deg;
use tank_core::special::{GATLINGBULLETS, GATLINGSPINSPEED, GATLING_FIRE_INTERVAL};
use tank_core::{
    Battle, BattleSettings, Cell, EquipmentKind, EquipmentSnapshot, GameRng, Maze, MazeOptions,
    Point, ProjectileKind, RenderSnapshot, RoundPhase, SplitMix64, TankInput, TankPose, ToroPhase,
    WeaponKind,
};

fn weapon_name(weapon: WeaponKind) -> &'static str {
    match weapon {
        WeaponKind::Bullet => "bullet",
        WeaponKind::Laser => "laser",
        WeaponKind::Frag => "frag",
        WeaponKind::Gatling => "gatling",
        WeaponKind::Homing => "homing",
        WeaponKind::RcMissile => "rc_missile",
        WeaponKind::DeathRay => "death_ray",
        WeaponKind::Mine => "mine",
    }
}

fn mask(input: TankInput) -> u8 {
    u8::from(input.left)
        | u8::from(input.forward) << 1
        | u8::from(input.right) << 2
        | u8::from(input.backward) << 3
        | u8::from(input.fire) << 4
}

fn duel_maze(layout: &str, seed: u64, mixed: bool) -> Result<Maze, Box<dyn Error>> {
    let (width, height) = match layout {
        "open" => (7, 4),
        "corridor" => (13, 3),
        "classic" if mixed => (8, 5),
        "classic" => (6, 4),
        _ => return Err(format!("unknown maze layout {layout}").into()),
    };
    if layout == "open" {
        let passages = (0..width).flat_map(|x| {
            (0..height).flat_map(move |y| {
                [(x + 1, y), (x, y + 1)]
                    .into_iter()
                    .filter(move |&(nx, ny)| nx < width && ny < height)
                    .map(move |(nx, ny)| (Cell::new(x, y), Cell::new(nx, ny)))
            })
        });
        return Ok(Maze::from_passages(
            width,
            height,
            &passages.collect::<Vec<_>>(),
        )?);
    }
    Ok(Maze::generate(
        MazeOptions {
            width,
            height,
            open_dead_ends: false,
        },
        &mut SplitMix64::new(seed),
    )?)
}

fn write_sources(out: &mut impl Write, frame: &RenderSnapshot) -> io::Result<()> {
    let bullets = frame
        .bullets()
        .iter()
        .map(|shot| ("bullet", shot.owner, shot.position, shot.velocity));
    let projectiles = frame
        .projectiles()
        .iter()
        .filter(|shot| shot.opacity == 1.0)
        .map(|shot| {
            let kind = match shot.kind {
                ProjectileKind::FragBomb => "frag",
                ProjectileKind::Fragment => "fragment",
                ProjectileKind::Gatling => "gatling",
                ProjectileKind::Homing => "homing",
                ProjectileKind::RcMissile => "rc_missile",
            };
            (kind, shot.owner, shot.position, shot.velocity)
        });
    let mut sep = "";
    for (kind, owner, p, v) in bullets.chain(projectiles) {
        write!(
            out,
            "{sep}[\"{kind}\",{owner},{},{},{},{}]",
            p.x, p.y, v.x, v.y
        )?;
        sep = ",";
    }
    write!(out, "],\"beams\":[")?;
    let lasers = frame
        .lasers()
        .iter()
        .map(|view| ("laser", view.owner, &view.points));
    let rays = frame
        .death_rays()
        .iter()
        .filter(|view| view.warmup_left == 0)
        .map(|view| ("death_ray", view.owner, &view.points));
    for (index, (kind, owner, points)) in lasers.chain(rays).enumerate() {
        let points: Vec<_> = points.iter().map(|p| [p.x, p.y]).collect();
        write!(
            out,
            "{}[\"{kind}\",{owner},{points:?}]",
            if index == 0 { "" } else { "," }
        )?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [mode, seed, maximum, optional @ ..] = args.as_slice() else {
        return Err("usage: duel_runner <mode> <seed> <ticks> [classic|open|corridor]".into());
    };
    let seed = seed.parse::<u64>()?;
    let maximum = maximum.parse::<u64>()?;
    let mixed = mode == "mixed";
    let layout = optional.first().map_or("classic", String::as_str);
    let maze = duel_maze(layout, seed, mixed)?;
    let (width, height) = maze.dimensions();
    let start = if layout == "open" {
        Cell::new(1, 1 + (seed % 2) as u32)
    } else {
        Cell::new(1, 1)
    };
    let reachable = maze.reachable_from(start);
    // Use a reachable cell with room to maneuver. Mirror the player IDs on odd seeds.
    let distances = maze.distances_from(start).ok_or("invalid start cell")?;
    let end = reachable
        .iter()
        .copied()
        .filter(|&cell| cell != start)
        .min_by(|&a, &b| {
            let spacing = match layout {
                "open" => 4.0 + (seed % 3) as f64 * 0.33,
                "corridor" => 12.0 + (seed % 5) as f64,
                _ if mixed => 9.0,
                _ if mode == "el_toro" => 1.0,
                _ => 4.0,
            };
            let cost = |cell| (distances.distance_to(cell).unwrap_or_default() - spacing).abs();
            cost(a).total_cmp(&cost(b))
        })
        .ok_or("seed has no reachable opponent spawn")?;
    let first = maze.cell_center(start).ok_or("invalid start cell")?;
    let second = maze.cell_center(end).ok_or("invalid end cell")?;
    let angle = (second.x - first.x).atan2(first.y - second.y).to_degrees();
    let mut spawns = [
        TankPose::new(first, angle),
        TankPose::new(second, angle + 180.0),
    ];
    if seed % 2 != 0 {
        spawns.reverse();
    }
    let settings = BattleSettings::default();
    let mut fixture_rng = SplitMix64::new(seed);
    let mut battle = match layout {
        "corridor" => Battle::new_random_round(
            2,
            settings,
            Some(MazeOptions {
                width,
                height,
                open_dead_ends: false,
            }),
            seed,
        )?,
        "open" => {
            for pose in &mut spawns {
                pose.angle_deg += f64::from(fixture_rng.rand_int(7)) * 10.0 - 30.0;
                pose.position.y += (fixture_rng.rand_01() - 0.5) * maze.scale() * 0.36;
            }
            Battle::new(maze, settings, &spawns)?
        }
        _ => Battle::new(maze, settings, &spawns)?,
    };
    let initial_snapshot = battle.snapshot();
    let initial = match mode.as_str() {
        "bullet" | "mixed" | "el_toro" | "shield" => WeaponKind::Bullet,
        "laser" => WeaponKind::Laser,
        "frag" => WeaponKind::Frag,
        "gatling" => WeaponKind::Gatling,
        "homing" => WeaponKind::Homing,
        "rc_missile" => WeaponKind::RcMissile,
        "death_ray" => WeaponKind::DeathRay,
        "mine" => WeaponKind::Mine,
        _ => return Err(format!("unknown duel mode {mode}").into()),
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    write!(out, "{{\"width\":{width},\"height\":{height},\"spawns\":[")?;
    for (id, pose) in initial_snapshot
        .tanks()
        .iter()
        .map(|tank| tank.pose)
        .enumerate()
    {
        write!(
            out,
            "{}[{},{},{}]",
            if id == 0 { "" } else { "," },
            pose.position.x,
            pose.position.y,
            pose.angle_deg
        )?;
    }
    write!(out, "],\"passages\":[")?;
    let mut separator = "";
    for x in 0..width {
        for y in 0..height {
            for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                if battle
                    .maze()
                    .has_passage(Cell::new(x, y), Cell::new(nx, ny))
                {
                    write!(out, "{separator}[[{x},{y}],[{nx},{ny}]]")?;
                    separator = ",";
                }
            }
        }
    }
    let mut enabled = WeaponKind::IMPLEMENTED_SPECIALS;
    if layout != "classic" {
        for upper in (1..enabled.len()).rev() {
            enabled.swap(upper, fixture_rng.rand_int((upper + 1) as u32) as usize);
        }
    }
    battle.set_enabled_specials(if mixed { &enabled } else { &[] });
    for id in 0..spawns.len() {
        if initial != WeaponKind::Bullet && !battle.debug_set_weapon(id, initial) {
            return Err("failed to arm duel tank".into());
        }
    }
    let equipment = match mode.as_str() {
        "el_toro" => Some(EquipmentKind::ElToro),
        "shield" => Some(EquipmentKind::Shield),
        _ => None,
    };
    if let Some(kind) = equipment {
        for id in 0..spawns.len() {
            if !battle.set_equipment(id, Some(kind)) {
                return Err("failed to equip duel tank".into());
            }
        }
    }
    if mixed {
        // Matches can finish before the natural spawn timer. Use the sandbox's
        // normal crate spawner, then share these starting cells with AS1.
        for _ in 0..3 {
            battle.debug_spawn_crate();
        }
    }
    let mut before = battle.snapshot();
    let crates = before
        .crates()
        .iter()
        .filter_map(|item| {
            battle
                .maze()
                .cell_at(item.position)
                .map(|cell| [cell.x, cell.y])
        })
        .collect::<Vec<_>>();
    writeln!(out, "],\"starting_crates\":{crates:?}}}")?;
    let mut bots = [0, 1].map(|id| LaikaBot::new(id, settings).with_round_start_seed(seed));
    let mut held = [false; 2];
    let mut gatling = [0_u32; 2];
    for tick in 0..maximum {
        if mixed
            && layout != "classic"
            && tick > 0
            && tick % 45 == 0
            && battle.phase() == RoundPhase::Playing
            && before.crates().len() < 4
            && battle.debug_spawn_crate()
        {
            before = battle.snapshot();
        }
        let input: [TankInput; 2] =
            std::array::from_fn(|id| bots[id].input(battle.maze(), &before));
        let report = battle.step(&input)?;
        let after = battle.snapshot();
        let mut shots = [0; 4]; // laser, frag launch, frag second trigger, gatling rounds
        let mut pickups = 0;
        let mut events = Vec::new();
        write!(
            out,
            "{{\"tick\":{},\"inputs\":{:?},\"tanks\":[",
            after.tick(),
            input.map(mask)
        )?;
        for (id, (old, tank)) in before.tanks().iter().zip(after.tanks()).enumerate() {
            let pulled = input[id].fire && !held[id];
            let pickup = old.weapon == WeaponKind::Bullet && tank.weapon != WeaponKind::Bullet;
            pickups += u8::from(pickup);
            if pickup {
                events.push(("pickup", weapon_name(tank.weapon), id));
            }
            let frag = |frame: &tank_core::RenderSnapshot| {
                frame
                    .projectiles()
                    .iter()
                    .any(|shot| shot.owner == id && shot.kind == ProjectileKind::FragBomb)
            };
            if pulled && old.alive {
                match old.weapon {
                    WeaponKind::Laser if before.aimers().iter().any(|a| a.owner == id) => {
                        shots[0] += u8::from(after.lasers().iter().any(|laser| laser.owner == id));
                    }
                    WeaponKind::Frag if frag(&before) => shots[2] += 1,
                    WeaponKind::Frag => {
                        shots[1] +=
                            u8::from(frag(&after) || report.hits.iter().any(|hit| hit.owner == id));
                    }
                    _ => {}
                }
            }
            if old.weapon == WeaponKind::Gatling
                && (pulled || gatling[id] > 0)
                && input[id].fire
                && old.alive
            {
                gatling[id] += 1;
                let first = GATLINGSPINSPEED + GATLING_FIRE_INTERVAL - 1;
                if let Some(since_first) = gatling[id].checked_sub(first) {
                    if since_first % GATLING_FIRE_INTERVAL == 0
                        && since_first / GATLING_FIRE_INTERVAL < GATLINGBULLETS
                    {
                        let from = tank.pose.position;
                        let heading = direction_from_angle_deg(tank.pose.angle_deg);
                        let muzzle = battle.maze().scale() * BULLET_MUZZLE_OFFSET;
                        let to =
                            Point::new(from.x + heading.x * muzzle, from.y + heading.y * muzzle);
                        if !battle.maze().hit_wall(to.x, to.y)
                            && battle.maze().wall_entry_fraction(from, to).is_none()
                        {
                            shots[3] += 1;
                            events.push(("fire", "gatling", id));
                        }
                    }
                }
            } else {
                gatling[id] = 0;
            }
            held[id] = input[id].fire;
            let weapon = weapon_name(old.weapon);
            let present = |frame: &RenderSnapshot, kind| {
                frame
                    .projectiles()
                    .iter()
                    .any(|p| p.owner == id && p.kind == kind)
            };
            let launched = match old.weapon {
                WeaponKind::Bullet => tank.live_bullets > old.live_bullets,
                WeaponKind::Laser => {
                    !before.lasers().iter().any(|view| view.owner == id)
                        && after.lasers().iter().any(|view| view.owner == id)
                }
                WeaponKind::DeathRay => {
                    !before.death_rays().iter().any(|view| view.owner == id)
                        && after.death_rays().iter().any(|view| view.owner == id)
                }
                WeaponKind::Mine => tank.mines_left < old.mines_left && pulled,
                WeaponKind::Frag => !frag(&before) && frag(&after),
                WeaponKind::Homing => {
                    !present(&before, ProjectileKind::Homing)
                        && present(&after, ProjectileKind::Homing)
                }
                WeaponKind::RcMissile => {
                    !present(&before, ProjectileKind::RcMissile)
                        && present(&after, ProjectileKind::RcMissile)
                }
                WeaponKind::Gatling => false,
            };
            if launched {
                events.push(("fire", weapon, id));
            }
            if pulled && old.weapon == WeaponKind::Frag && frag(&before) && !frag(&after) {
                events.push(("detonate", weapon, id));
            }
            for view in before.equipment() {
                match *view {
                    EquipmentSnapshot::Shield { owner, impacts_left, .. } if owner == id => {
                        let remaining = after.equipment().iter().find_map(|view| match *view {
                            EquipmentSnapshot::Shield { owner, impacts_left, .. } if owner == id => Some(impacts_left),
                            _ => None,
                        });
                        for _ in remaining.unwrap_or(impacts_left)..impacts_left {
                            events.push(("block", "shield", id));
                        }
                    }
                    EquipmentSnapshot::ElToro { owner, phase: ToroPhase::Ready, .. } if owner == id
                        && after.equipment().iter().any(|view| matches!(view,
                            EquipmentSnapshot::ElToro { owner, phase: ToroPhase::Charging { .. }, .. } if *owner == id)) => {
                        events.push(("fire", "el_toro", id));
                    }
                    _ => {}
                }
            }
            write!(out, "{}{{\"id\":{id},\"position\":[{},{}],\"angle_deg\":{},\"alive\":{},\"control_locked\":{},\"weapon\":\"{}\",\"score\":{},\"status\":\"{:?}\"}}", if id == 0 { "" } else { "," }, tank.pose.position.x, tank.pose.position.y, tank.pose.angle_deg, tank.alive, tank.control_locked, weapon_name(tank.weapon), tank.score, bots[id].status())?;
        }
        let hits = report
            .hits
            .iter()
            .map(|hit| [hit.owner, hit.victim])
            .collect::<Vec<_>>();
        write!(
            out,
            "],\"shots\":{shots:?},\"pickups\":{pickups},\"hits\":{hits:?},\"events\":["
        )?;
        for (index, (event, kind, id)) in events.into_iter().enumerate() {
            write!(
                out,
                "{}[\"{event}\",\"{kind}\",{id}]",
                if index == 0 { "" } else { "," }
            )?;
        }
        write!(out, "],\"sources\":[")?;
        write_sources(&mut out, &after)?;
        let rams: Vec<_> = after
            .toro_trails()
            .iter()
            .filter(|trail| trail.age == 0)
            .map(|trail| trail.owner)
            .collect();
        let mines: Vec<_> = after
            .mines()
            .iter()
            .map(|mine| [mine.owner as f64, mine.position.x, mine.position.y])
            .collect();
        writeln!(
            out,
            "],\"rams\":{rams:?},\"mines\":{mines:?},\"playing\":{},\"frozen\":{}}}",
            after.phase() == RoundPhase::Playing,
            after.frozen()
        )?;
        if after.frozen() {
            break;
        }
        before = after;
    }
    out.flush()?;
    Ok(())
}
