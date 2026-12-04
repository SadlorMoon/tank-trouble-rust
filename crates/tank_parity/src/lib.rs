//! JSON adapter for the public, headless battle API.

use serde::Deserialize;
use serde_json::{json, Value};
use tank_core::{
    Battle, BattleSettings, Cell, EquipmentKind, EquipmentSnapshot, Maze, MazeOptions, Point,
    RoundPhase, SplitMix64, TankInput, TankPose, ToroPhase, WeaponKind,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    width: u32,
    height: u32,
    #[serde(default)]
    seed: u64,
    // When omitted, generate from the supplied seed. An empty list is a closed grid.
    passages: Option<Vec<[[u32; 2]; 2]>>,
    spawns: Vec<[f64; 3]>,
    #[serde(default)]
    specials: Vec<Weapon>,
    #[serde(default)]
    equipment: Vec<Option<Equipment>>,
    #[serde(default)]
    prelude: Vec<Vec<Input>>,
    #[serde(default)]
    inputs: Vec<Vec<Input>>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Weapon {
    Laser,
    Frag,
    Gatling,
    Homing,
    RcMissile,
    DeathRay,
    Mine,
}

impl From<Weapon> for WeaponKind {
    fn from(value: Weapon) -> Self {
        match value {
            Weapon::Laser => Self::Laser,
            Weapon::Frag => Self::Frag,
            Weapon::Gatling => Self::Gatling,
            Weapon::Homing => Self::Homing,
            Weapon::RcMissile => Self::RcMissile,
            Weapon::DeathRay => Self::DeathRay,
            Weapon::Mine => Self::Mine,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Equipment {
    ElToro,
    Shield,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Input {
    forward: bool,
    backward: bool,
    left: bool,
    right: bool,
    fire: bool,
    remote_aim: Option<[f64; 2]>,
}

fn drive(
    battle: &mut Battle,
    commands: &[Input],
) -> Result<tank_core::TickReport, Box<dyn std::error::Error>> {
    if commands.len() != battle.tanks().len() {
        return Err("each tick must supply precisely one input per tank".into());
    }
    for (id, command) in commands.iter().enumerate() {
        battle.set_remote_aim(id, command.remote_aim.map(|[x, y]| Point::new(x, y)));
    }
    let inputs: Vec<_> = commands
        .iter()
        .map(|c| TankInput {
            forward: c.forward,
            backward: c.backward,
            left: c.left,
            right: c.right,
            fire: c.fire,
        })
        .collect();
    Ok(battle.step(&inputs)?)
}

fn point(p: Point) -> [f64; 2] {
    [p.x, p.y]
}

fn points(sequence: &[Point]) -> Vec<[f64; 2]> {
    sequence.iter().copied().map(point).collect()
}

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

fn describe_maze(maze: &Maze) -> Value {
    let (width, height) = maze.dimensions();
    let cells: Vec<_> = (0..width)
        .flat_map(|x| (0..height).map(move |y| Cell::new(x, y)))
        .collect();
    let walls: Vec<_> = maze
        .wall_segments()
        .iter()
        .map(|wall| [point(wall.start()), point(wall.end())])
        .collect();
    let distances: Vec<_> = cells
        .iter()
        .map(|&from| {
            let field = maze.distances_from(from).expect("start is a maze cell");
            cells
                .iter()
                .map(|&to| field.distance_to(to))
                .collect::<Vec<_>>()
        })
        .collect();
    let penalties = maze.dead_end_penalties(5);
    let dead_ends: Vec<_> = cells
        .iter()
        .map(|&cell| penalties.penalty_at(cell))
        .collect();
    let reachable: Vec<_> = maze
        .reachable_from(Cell::new(0, 0))
        .iter()
        .map(|cell| [cell.x, cell.y])
        .collect();
    json!({"dimensions":[width,height], "scale":maze.scale(), "wall_thickness":maze.wall_thickness(),
           "walls":walls, "dead_ends":dead_ends, "reachable":reachable, "distances":distances})
}

fn frame(battle: &Battle, base_tick: u64, hits: &[tank_core::Hit]) -> Value {
    use tank_core::special::ProjectileKind;
    let snapshot = battle.snapshot();
    let (phase, countdown) = match snapshot.phase() {
        RoundPhase::Playing => ("playing", 0),
        RoundPhase::Aftermath { ticks_left } => ("aftermath", ticks_left),
        RoundPhase::Frozen { ticks_left } => ("frozen", ticks_left),
        RoundPhase::Reset { ticks_left } => ("reset", ticks_left),
    };
    let tanks: Vec<_> = snapshot.tanks().iter().map(|t| json!({
        "id":t.id, "position":point(t.pose.position), "angle_deg":t.pose.angle_deg, "alive":t.alive,
        "score":t.score, "weapon":weapon_name(t.weapon), "live_bullets":t.live_bullets, "mines_left":t.mines_left,
        "control_locked":t.control_locked, "probes":points(&t.collision_points),
    })).collect();
    let bullets: Vec<_> = battle.bullets().iter().map(|b| json!({
        "owner":b.owner(), "position":point(b.position()), "velocity":point(b.velocity()), "ticks_left":b.ticks_left(),
    })).collect();
    let projectiles: Vec<_> = snapshot
        .projectiles()
        .iter()
        .map(|p| {
            json!({
                "kind":match p.kind {
                    ProjectileKind::FragBomb => "frag",
                    ProjectileKind::Fragment => "fragment",
                    ProjectileKind::Gatling => "gatling",
                    ProjectileKind::Homing => "homing",
                    ProjectileKind::RcMissile => "rc_missile",
                },
                "owner":p.owner, "position":point(p.position), "velocity":point(p.velocity),
                "angle_deg":p.angle_deg, "opacity":p.opacity, "homing_active":p.homing_active,
            })
        })
        .collect();
    let crates: Vec<_> = snapshot.crates().iter().map(|c| json!({
        "position":point(c.position), "angle_deg":c.angle_deg, "size":c.scale*20.0, "landed":c.landed,
    })).collect();
    let aimers: Vec<_> = snapshot
        .aimers()
        .iter()
        .map(|a| {
            json!({
                "owner":a.owner, "points":points(&a.points), "reflection":a.reflection,
            })
        })
        .collect();
    let lasers: Vec<_> = snapshot
        .lasers()
        .iter()
        .map(|l| {
            json!({
                "owner":l.owner, "points":points(&l.points),
            })
        })
        .collect();
    let remote_signals: Vec<_> = snapshot.remote_signals().iter().map(|s| json!({
        "owner":s.owner, "source":point(s.source), "target":point(s.target), "phase":s.phase, "diameter":s.diameter,
    })).collect();
    let death_rays: Vec<_> = snapshot
        .death_rays()
        .iter()
        .map(|r| {
            json!({
                "owner":r.owner, "origin":point(r.origin), "warmup_left":r.warmup_left,
                "active_left":r.active_left, "charge_radius":r.charge_radius,
                "thickness":r.thickness, "points":points(&r.points),
            })
        })
        .collect();
    let mines: Vec<_> = snapshot.mines().iter().map(|m| json!({
        "owner":m.owner, "position":point(m.position), "angle_deg":m.angle_deg, "settled":m.settled,
        "opacity":m.opacity, "deadly_delay":m.deadly_delay, "armed":m.armed,
        "detonation_left":m.detonation_left, "trigger_radius":m.trigger_radius,
    })).collect();
    let equipment: Vec<_> = snapshot
        .equipment()
        .iter()
        .map(|e| match *e {
            EquipmentSnapshot::ElToro {
                owner,
                phase,
                horns,
                radius,
                impacts_left,
            } => {
                let (phase, countdown) = match phase {
                    ToroPhase::Ready => ("ready", 0),
                    ToroPhase::Charging { ticks_left } => ("charging", ticks_left),
                    ToroPhase::Running { ticks_left } => ("running", ticks_left),
                };
                json!({"owner":owner, "kind":"el_toro", "phase":phase, "countdown":countdown,
                   "horns":points(&horns), "radius":radius, "impacts_left":impacts_left})
            }
            EquipmentSnapshot::Shield {
                owner,
                center,
                radius,
                impacts_left,
                wave_phase,
                impacts,
            } => {
                let offsets: Vec<_> = impacts
                    .into_iter()
                    .flatten()
                    .map(|impact| json!({"offset": point(impact.offset), "age":impact.age}))
                    .collect();
                json!({"owner":owner, "kind":"shield", "center":point(center), "radius":radius,
                   "impacts_left":impacts_left,"wave_phase":wave_phase,"impacts":offsets})
            }
            EquipmentSnapshot::ElectroShield {
                owner,
                center,
                radius,
                charges_left,
                ticks_left,
                pulse_phase,
            } => {
                json!({"owner":owner, "kind":"electro_shield", "center":point(center), "radius":radius,
                   "charges_left":charges_left, "ticks_left":ticks_left, "pulse_phase":pulse_phase})
            }
        })
        .collect();
    let trails: Vec<_> = snapshot
        .toro_trails()
        .iter()
        .map(|trail| {
            json!({
                "owner":trail.owner, "corners":points(&trail.corners), "age":trail.age,
            })
        })
        .collect();
    let hits: Vec<_> = hits.iter().map(|h| [h.owner, h.victim]).collect();
    json!({
        "tick":battle.tick()-base_tick, "round":snapshot.round_number(), "phase":phase, "countdown":countdown,
        "tanks":tanks, "bullets":bullets, "projectiles":projectiles, "crates":crates, "aimers":aimers,
        "lasers":lasers, "remote_signals":remote_signals, "death_rays":death_rays, "mines":mines,
        "equipment":equipment, "toro_trails":trails, "hits":hits,
    })
}

/// Execute the optional pickup prelude, then capture frame zero and every input frame.
/// Maze data is indexed by round number. Cell arrays use x-major, then y order.
pub fn run(scenario: Scenario) -> Result<Value, Box<dyn std::error::Error>> {
    let Scenario {
        width,
        height,
        seed,
        passages,
        spawns,
        specials,
        equipment,
        prelude,
        inputs,
    } = scenario;
    if width == 0 || height == 0 || width > 16 || height > 16 {
        return Err("parity maze axes must be in 1..=16 (all-pairs trace)".into());
    }
    let maze = match passages {
        Some(passages) => {
            let edges: Vec<_> = passages
                .into_iter()
                .map(|[[ax, ay], [bx, by]]| (Cell::new(ax, ay), Cell::new(bx, by)))
                .collect();
            Maze::from_passages(width, height, &edges)?
        }
        None => Maze::generate(
            MazeOptions {
                width,
                height,
                open_dead_ends: false,
            },
            &mut SplitMix64::new(seed),
        )?,
    };
    let poses: Vec<_> = spawns
        .into_iter()
        .map(|[x, y, a]| TankPose::new(Point::new(x, y), a))
        .collect();
    let mut battle = Battle::new(maze, BattleSettings::default(), &poses)?;
    battle.set_enabled_specials(
        &specials
            .into_iter()
            .map(WeaponKind::from)
            .collect::<Vec<_>>(),
    );
    for commands in prelude {
        drive(&mut battle, &commands)?;
    }
    for (id, kind) in equipment.into_iter().enumerate() {
        let kind = kind.map(|kind| match kind {
            Equipment::ElToro => EquipmentKind::ElToro,
            Equipment::Shield => EquipmentKind::Shield,
        });
        if !battle.set_equipment(id, kind) {
            return Err(format!("equipment setup rejected for tank {id}").into());
        }
    }
    let base_tick = battle.tick();
    let mut round = battle.round_number();
    let mut mazes = vec![json!({"round":round,"maze":describe_maze(battle.maze())})];
    let mut frames = vec![frame(&battle, base_tick, &[])];
    for commands in inputs {
        let report = drive(&mut battle, &commands)?;
        if round != battle.round_number() {
            round = battle.round_number();
            mazes.push(json!({"round":round,"maze":describe_maze(battle.maze())}));
        }
        frames.push(frame(&battle, base_tick, &report.hits));
    }
    Ok(json!({"mazes":mazes, "frames":frames, "prelude_ticks":base_tick}))
}
