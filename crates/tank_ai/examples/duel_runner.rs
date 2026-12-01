//! Headless duel trace consumed by tools/parity/duel_parity.mjs. One JSON object per line.

use std::error::Error;
use std::io::{self, Write};

use tank_ai::LaikaBot;
use tank_core::bullet::BULLET_MUZZLE_OFFSET;
use tank_core::math::direction_from_angle_deg;
use tank_core::special::{GATLINGBULLETS, GATLINGSPINSPEED, GATLING_FIRE_INTERVAL};
use tank_core::{
    Battle, BattleSettings, Cell, Maze, MazeOptions, Point, ProjectileKind, SplitMix64, TankInput,
    TankPose, WeaponKind,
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

fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [mode, seed, maximum] = args.as_slice() else {
        return Err("usage: duel_runner <bullet|laser|frag|gatling|mixed> <seed> <ticks>".into());
    };
    let seed = seed.parse::<u64>()?;
    let maximum = maximum.parse::<u64>()?;
    let mixed = mode == "mixed";
    let (width, height) = if mixed { (8, 5) } else { (6, 4) };
    let options = MazeOptions {
        width,
        height,
        open_dead_ends: false,
    };
    let maze = Maze::generate(options, &mut SplitMix64::new(seed))?;
    let start = Cell::new(1, 1);
    let reachable = maze.reachable_from(start);
    // Use a reachable cell with room to maneuver. Mirror the player IDs on odd seeds.
    let distances = maze.distances_from(start).ok_or("invalid start cell")?;
    let end = reachable
        .iter()
        .copied()
        .filter(|&cell| cell != start)
        .min_by(|&a, &b| {
            let spacing = if mixed { 9.0 } else { 4.0 };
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
    let initial = match mode.as_str() {
        "bullet" | "mixed" => WeaponKind::Bullet,
        "laser" => WeaponKind::Laser,
        "frag" => WeaponKind::Frag,
        "gatling" => WeaponKind::Gatling,
        _ => return Err(format!("unknown duel mode {mode}").into()),
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    write!(out, "{{\"width\":{width},\"height\":{height},\"spawns\":[")?;
    for (id, pose) in spawns.iter().enumerate() {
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
                if maze.has_passage(Cell::new(x, y), Cell::new(nx, ny)) {
                    write!(out, "{separator}[[{x},{y}],[{nx},{ny}]]")?;
                    separator = ",";
                }
            }
        }
    }
    let settings = BattleSettings::default();
    let mut battle = Battle::new(maze, settings, &spawns)?;
    battle.set_enabled_specials(if mixed {
        &WeaponKind::IMPLEMENTED_SPECIALS
    } else {
        &[]
    });
    for id in 0..spawns.len() {
        if initial != WeaponKind::Bullet && !battle.debug_set_weapon(id, initial) {
            return Err("failed to arm duel tank".into());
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
    let mut bots = [0, 1].map(|id| LaikaBot::new(id, settings).with_round_start_pause());
    let mut held = [false; 2];
    let mut gatling = [0_u32; 2];
    for _ in 0..maximum {
        let input: [TankInput; 2] =
            std::array::from_fn(|id| bots[id].input(battle.maze(), &before));
        let report = battle.step(&input)?;
        let after = battle.snapshot();
        let mut shots = [0; 4]; // laser, frag launch, frag second trigger, gatling rounds
        let mut pickups = 0;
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
                        shots[3] += u8::from(
                            !battle.maze().hit_wall(to.x, to.y)
                                && battle.maze().wall_entry_fraction(from, to).is_none(),
                        );
                    }
                }
            } else {
                gatling[id] = 0;
            }
            held[id] = input[id].fire;
            write!(out, "{}{{\"id\":{id},\"position\":[{},{}],\"angle_deg\":{},\"alive\":{},\"control_locked\":{},\"weapon\":\"{}\",\"score\":{},\"status\":\"{:?}\"}}", if id == 0 { "" } else { "," }, tank.pose.position.x, tank.pose.position.y, tank.pose.angle_deg, tank.alive, tank.control_locked, weapon_name(tank.weapon), tank.score, bots[id].status())?;
        }
        let hits = report
            .hits
            .iter()
            .map(|hit| [hit.owner, hit.victim])
            .collect::<Vec<_>>();
        writeln!(
            out,
            "],\"shots\":{shots:?},\"pickups\":{pickups},\"hits\":{hits:?},\"frozen\":{}}}",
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
