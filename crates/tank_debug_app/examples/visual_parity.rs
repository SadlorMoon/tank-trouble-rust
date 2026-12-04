//! CPU-only captures from the desktop renderer. Pass up to five Flash PNGs
//! with repeated `-i PATH`, in the same order as the captures in `SCENES`.
//! Omit `-i` to also capture the extra Rust weapon scenes. Use `--out DIR` to
//! change where the PNGs are saved. Paths are relative to the working directory.

#![deny(unsafe_code)]
// The desktop binary already owns the imported modules' unit tests.
#![cfg(not(test))]

// The desktop app is binary-only. Compile its rendering modules in this example
// so it uses the same Frame without linking the app's window entry point.
#[allow(dead_code)]
#[path = "../src/assets.rs"]
mod assets;
#[allow(dead_code)]
#[path = "../src/interpolate.rs"]
mod interpolate;
#[allow(dead_code)]
#[path = "../src/menus.rs"]
mod menus;
#[allow(dead_code)]
#[path = "../src/input.rs"]
mod input;
#[allow(dead_code)]
#[path = "../src/arena_menu.rs"]
mod arena_menu;
#[allow(dead_code)]
#[path = "../src/spectator.rs"]
mod spectator;
#[allow(dead_code)]
#[path = "../src/theme.rs"]
mod theme;
#[allow(dead_code)]
#[path = "../src"]
mod desktop {
    pub mod render;
}
use desktop::render;

use desktop::render::{Frame, HEIGHT, WIDTH};
use interpolate::Snapshots;
use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tank_ai::LaikaStatus;
use tank_core::special::{DEATHRAYLIFETIME, DEATHRAYWARMUPTIME, HOMINGSTARTUPTIME, MINEDEADLY};
use tank_core::{
    Battle, BattleSettings, Cell, EquipmentKind, EquipmentSnapshot, Maze, ProjectileKind,
    ProjectileSnapshot, RenderSnapshot, TankInput, TankPose, WeaponKind,
};
use tiny_skia::{Color, IntRect, Pixmap, PixmapPaint, Transform};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SIZE: (usize, usize) = (998, (998 * HEIGHT + WIDTH / 2) / WIDTH);
const IDLE: TankInput = TankInput {
    forward: false,
    backward: false,
    left: false,
    right: false,
    fire: false,
};
const FIRE: TankInput = TankInput { fire: true, ..IDLE };
const SCENES: [&str; 5] = [
    "01-aimer",
    "02-destruction",
    "03-shield-toro",
    "04-shield-hit",
    "05-shield-frag",
];

fn main() -> Result<()> {
    let mut output =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tank_parity/target/visual_parity");
    let mut references = Vec::<(PathBuf, Option<IntRect>)>::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--out") => output = required(args.next(), "--out PATH")?.into(),
            Some("-i") if references.len() < SCENES.len() => {
                references.push((required(args.next(), "-i PNG")?.into(), None));
            }
            Some("--crop") => {
                let (_, crop) = references
                    .last_mut()
                    .ok_or("--crop requires a preceding -i")?;
                let value = required(args.next(), "--crop X,Y,W,H")?;
                let values = value
                    .to_str()
                    .ok_or("invalid --crop")?
                    .split(',')
                    .map(str::parse::<i32>)
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                let [x, y, w, h] = values.as_slice() else {
                    return Err("--crop requires X,Y,W,H".into());
                };
                *crop = Some(
                    IntRect::from_xywh(*x, *y, (*w).try_into()?, (*h).try_into()?)
                        .ok_or("invalid crop rectangle")?,
                );
            }
            Some("--help" | "-h") => {
                println!("visual_parity [--out DIR] [-i FLASH.png [--crop X,Y,W,H]]...");
                println!("Reference order: {}", SCENES.join(", "));
                println!("Omit -i for Rust-only captures, including the extra weapon scenes.");
                println!("Default output: {}", output.display());
                return Ok(());
            }
            _ => return Err(format!("invalid argument: {}", arg.to_string_lossy()).into()),
        }
    }
    let references = references
        .into_iter()
        .map(|(path, crop)| -> Result<Pixmap> {
            let image = Pixmap::load_png(&path)
                .map_err(|error| format!("cannot load PNG {}: {error}", path.display()))?;
            match crop {
                Some(rect)
                    if rect.x() >= 0
                        && rect.y() >= 0
                        && rect.right() as u32 <= image.width()
                        && rect.bottom() as u32 <= image.height() =>
                {
                    image
                        .clone_rect(rect)
                        .ok_or_else(|| "cannot crop PNG".into())
                }
                Some(_) => Err(format!("crop outside {}", path.display()).into()),
                None => Ok(image),
            }
        })
        .collect::<Result<Vec<_>>>()?;
    fs::create_dir_all(&output)?;

    let captures = [
        aimer(&output)?,
        destruction(&output)?,
        shield_toro(&output)?,
        shield_hit()?,
        shield_frag(&output)?,
    ];
    for (index, (name, capture)) in SCENES.iter().zip(captures).enumerate() {
        save(&output, name, &capture)?;
        if let Some(reference) = references.get(index) {
            let comparison = side_by_side(reference, &capture)?;
            save(&output, &format!("{name}-compare"), &comparison)?;
        }
    }
    if references.is_empty() {
        death_ray(&output)?;
        rc_missile(&output)?;
        mine_field(&output)?;
        gatling_homing(&output)?;
    }
    Ok(())
}

fn required(value: Option<OsString>, usage: &str) -> Result<OsString> {
    value.ok_or_else(|| format!("missing argument for {usage}").into())
}

struct Capture {
    battle: Battle,
    frame: Frame,
    snapshots: Snapshots,
}

impl Capture {
    fn new(red: (u32, u32, f64), black: (u32, u32, f64)) -> Result<Self> {
        let mut passages = Vec::new();
        for y in 0..4 {
            for x in 0..7 {
                let cell = Cell::new(x, y);
                if x < 6 && ![(1, 0), (4, 2), (0, 3)].contains(&(x, y)) {
                    passages.push((cell, Cell::new(x + 1, y)));
                }
                if y < 3 && ![(0, 0), (3, 0), (1, 1), (3, 2), (5, 2)].contains(&(x, y)) {
                    passages.push((cell, Cell::new(x, y + 1)));
                }
            }
        }
        let maze = Maze::from_passages(7, 4, &passages)?;
        let spawns = [red, black]
            .map(|(x, y, angle)| TankPose::new(maze.cell_center(Cell::new(x, y)).unwrap(), angle));
        let battle = Battle::new(maze, BattleSettings::default(), &spawns)?;
        let snapshots = Snapshots::new(&battle);
        let mut capture = Self {
            battle,
            frame: Frame::new()?,
            snapshots,
        };
        capture.refresh()?;
        Ok(capture)
    }

    fn draw(&mut self) -> Result<()> {
        self.frame.draw(
            self.snapshots.frame(1.0),
            false,
            Some(LaikaStatus::Idle),
            SIZE,
        )?;
        Ok(())
    }

    fn refresh(&mut self) -> Result<()> {
        self.snapshots.refresh_sandbox(&self.battle);
        self.draw()
    }

    fn step(&mut self, inputs: [TankInput; 2]) -> Result<()> {
        self.battle.step(&inputs)?;
        self.snapshots.advance(&self.battle);
        self.draw()
    }

    fn snapshot(&self) -> &RenderSnapshot {
        self.snapshots.current()
    }

    fn idle(&mut self, ticks: usize) -> Result<()> {
        self.run_ticks([IDLE; 2], ticks)
    }

    fn run_ticks(&mut self, inputs: [TankInput; 2], ticks: usize) -> Result<()> {
        for _ in 0..ticks {
            self.step(inputs)?;
        }
        Ok(())
    }

    fn save_frame(&self, output: &Path, name: &str) -> Result<()> {
        save(output, name, &self.pixels()?)
    }

    fn pixels(&self) -> Result<Pixmap> {
        let mut image = pixmap(SIZE.0 as u32, SIZE.1 as u32)?;
        for (rgba, &rgb) in image
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.frame.pixels())
        {
            *rgba = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255];
        }
        Ok(image)
    }
}

fn aimer(output: &Path) -> Result<Pixmap> {
    let mut capture = Capture::new((1, 3, 250.0), (5, 0, 20.0))?;
    for id in 0..2 {
        assert!(capture.battle.debug_set_weapon(id, WeaponKind::Laser));
    }
    capture.idle(1)?;
    assert_eq!(capture.snapshot().aimers().len(), 2);
    let first = capture.pixels()?;
    capture.idle(1)?;
    let second = capture.pixels()?;
    assert_ne!(first.data(), second.data());
    save(output, "01-aimer-next-draw", &second)?;
    Ok(first)
}

fn destruction(output: &Path) -> Result<Pixmap> {
    let mut capture = Capture::new((3, 1, 270.0), (2, 1, 180.0))?;
    assert!(capture.battle.debug_spawn_crate());
    capture.refresh()?;
    capture.idle(18)?;
    capture.step([FIRE, IDLE])?;
    for _ in 0..20 {
        if !capture.snapshot().tanks()[1].alive {
            break;
        }
        capture.idle(1)?;
    }
    assert!(!capture.snapshot().tanks()[1].alive);
    capture.idle(7)?;
    let smoke = capture.pixels()?;
    for _ in 0..125 {
        if capture.snapshot().frozen() {
            break;
        }
        capture.idle(1)?;
    }
    assert!(capture.snapshot().frozen());
    assert!(capture.battle.scores()[0] > 0);
    save(output, "02-destruction-score", &capture.pixels()?)?;
    Ok(smoke)
}

fn shield_toro(output: &Path) -> Result<Pixmap> {
    let mut capture = Capture::new((4, 1, 270.0), (2, 0, 65.0))?;
    assert!(capture.battle.set_equipment(0, Some(EquipmentKind::Shield)));
    assert!(capture.battle.set_equipment(1, Some(EquipmentKind::ElToro)));
    capture.idle(22)?;
    let growing = capture.pixels()?;
    capture.idle(16)?;
    save(output, "03-shield-toro-full", &capture.pixels()?)?;
    Ok(growing)
}

fn shield_hit() -> Result<Pixmap> {
    let mut capture = Capture::new((4, 1, 90.0), (2, 1, 90.0))?;
    assert!(capture.battle.set_equipment(0, Some(EquipmentKind::Shield)));
    assert!(capture.battle.debug_spawn_crate());
    capture.refresh()?;
    capture.idle(37)?;
    capture.step([IDLE, FIRE])?;
    for _ in 0..30 {
        if capture.snapshot().equipment().iter().any(|item| {
            matches!(
                item,
                EquipmentSnapshot::Shield {
                    impacts_left: 1,
                    ..
                }
            )
        }) {
            return capture.pixels();
        }
        capture.idle(1)?;
    }
    Err("no shield impact in the capture".into())
}

fn shield_frag(output: &Path) -> Result<Pixmap> {
    let mut capture = Capture::new((4, 1, 20.0), (2, 1, 90.0))?;
    assert!(capture.battle.set_equipment(0, Some(EquipmentKind::Shield)));
    assert!(capture.battle.debug_set_weapon(0, WeaponKind::Frag));
    assert!(capture.battle.debug_spawn_crate());
    capture.refresh()?;
    capture.idle(38)?;
    capture.step([FIRE, IDLE])?;
    capture.idle(4)?;
    let bomb = capture.snapshot().projectiles()[0].position;
    let red = capture.snapshot().tanks()[0].pose.position;
    assert!(capture.snapshot().equipment().iter().any(|item| {
        matches!(item, EquipmentSnapshot::Shield { radius, .. }
            if (red.x - bomb.x).hypot(red.y - bomb.y) < *radius)
    }));
    capture.step([FIRE, IDLE])?;
    assert!(capture
        .snapshot()
        .projectiles()
        .iter()
        .any(|shot| shot.kind == ProjectileKind::Fragment));
    save(output, "05-shield-frag-burst", &capture.pixels()?)?;
    capture.idle(1)?;
    assert!(capture.snapshot().tanks()[0].alive);
    capture.pixels()
}

fn death_ray(output: &Path) -> Result<()> {
    let mut capture = Capture::new((1, 1, 90.0), (5, 2, 270.0))?;
    assert!(capture.battle.debug_set_weapon(0, WeaponKind::DeathRay));
    capture.step([FIRE, IDLE])?;
    capture.idle((DEATHRAYWARMUPTIME - 1) as usize)?;
    let ray = &capture.snapshot().death_rays()[0];
    assert_eq!(ray.warmup_left, 1);
    assert!(ray.charge_radius > 0.0 && ray.points.is_empty());
    capture.save_frame(output, "06-death_ray-charge")?;

    capture.idle(1)?;
    let ray = &capture.snapshot().death_rays()[0];
    assert_eq!(ray.active_left, DEATHRAYLIFETIME - 1);
    assert!(ray.points.len() > 2 && ray.charge_radius > 0.0);
    capture.save_frame(output, "06-death_ray-ignition")?;

    capture.idle(4)?;
    let ray = &capture.snapshot().death_rays()[0];
    let full_width = ray.thickness;
    assert!(full_width > 0.0 && ray.charge_radius == 0.0);
    capture.save_frame(output, "06-death_ray-pulse")?;

    capture.idle((DEATHRAYLIFETIME - 4) as usize)?;
    let ray = &capture.snapshot().death_rays()[0];
    assert_eq!(ray.active_left, 0);
    assert!(ray.thickness > 0.0 && ray.thickness < full_width);
    capture.save_frame(output, "06-death_ray-fade")
}

fn missile(capture: &Capture, kind: ProjectileKind) -> Result<ProjectileSnapshot> {
    capture
        .snapshot()
        .projectiles()
        .iter()
        .find(|shot| shot.owner == 0 && shot.kind == kind)
        .copied()
        .ok_or_else(|| format!("no {kind:?} projectile in the capture").into())
}

fn rc_missile(output: &Path) -> Result<()> {
    let mut capture = Capture::new((1, 1, 90.0), (6, 3, 270.0))?;
    assert!(capture.battle.debug_set_weapon(0, WeaponKind::RcMissile));
    let launcher = capture.snapshot().tanks()[0].pose;
    capture.step([FIRE, IDLE])?;
    capture.idle(28)?;
    let straight = missile(&capture, ProjectileKind::RcMissile)?;
    let steer = TankInput {
        right: true,
        ..IDLE
    };
    capture.run_ticks([steer, IDLE], 5)?;
    let turning = missile(&capture, ProjectileKind::RcMissile)?;
    assert!(turning.angle_deg > straight.angle_deg && turning.velocity.y > 0.0);
    assert_eq!(capture.snapshot().tanks()[0].pose, launcher);
    capture.save_frame(output, "07-rc_missile-turn")?;

    let phase = capture.snapshot().remote_signals()[0].phase;
    capture.idle(7)?;
    let flying = missile(&capture, ProjectileKind::RcMissile)?;
    let signal = &capture.snapshot().remote_signals()[0];
    assert_eq!(signal.target, flying.position);
    assert_ne!(signal.phase, phase);
    assert!(flying.position.y > turning.position.y);
    capture.save_frame(output, "07-rc_missile-waves")
}

fn mine_field(output: &Path) -> Result<()> {
    let mut capture = Capture::new((3, 2, 90.0), (1, 2, 90.0))?;
    assert!(capture.battle.debug_set_weapon(0, WeaponKind::Mine));
    let start = capture.snapshot().tanks()[0].pose.position;
    capture.step([FIRE, IDLE])?;
    let forward = TankInput {
        forward: true,
        ..IDLE
    };
    capture.run_ticks([forward, IDLE], 4)?;
    let mine = &capture.snapshot().mines()[0];
    assert!(!mine.settled && mine.position.x < start.x);
    capture.save_frame(output, "08-mine_field-placement")?;

    capture.run_ticks([forward, IDLE], 6)?;
    capture.idle((MINEDEADLY - 10 - 5) as usize)?;
    let mine = &capture.snapshot().mines()[0];
    assert!(mine.settled && !mine.armed);
    assert_eq!(mine.deadly_delay, 5);
    capture.save_frame(output, "08-mine_field-blink-bright")?;
    capture.idle(4)?;
    assert_eq!(capture.snapshot().mines()[0].deadly_delay, 1);
    capture.save_frame(output, "08-mine_field-blink-dim")?;

    capture.idle(11)?;
    let mine = &capture.snapshot().mines()[0];
    assert!(!mine.armed && mine.opacity == 0.0);
    // The black tank crosses the mine. The countdown starts as it clears the probes.
    for _ in 0..40 {
        capture.step([IDLE, forward])?;
        let mine = &capture.snapshot().mines()[0];
        if mine.detonation_left == Some(1) {
            assert!(mine.armed && mine.opacity > 0.0);
            return capture.save_frame(output, "08-mine_field-warning");
        }
    }
    Err("no pre-detonation warning in the mine capture".into())
}

fn gatling_homing(output: &Path) -> Result<()> {
    let mut capture = Capture::new((1, 1, 90.0), (5, 3, 270.0))?;
    assert!(capture.battle.debug_set_weapon(0, WeaponKind::Gatling));
    // Hold fire through spin-up, then capture successive stages of the same burst.
    for (ticks, count, name) in [
        (22, 4, "09-gatling_homing-burst-early"),
        (9, 7, "09-gatling_homing-burst-late"),
    ] {
        capture.run_ticks([FIRE, IDLE], ticks)?;
        let shots = capture
            .snapshot()
            .projectiles()
            .iter()
            .filter(|shot| shot.owner == 0 && shot.kind == ProjectileKind::Gatling)
            .count();
        assert_eq!(shots, count);
        capture.save_frame(output, name)?;
    }

    let mut capture = Capture::new((0, 1, 90.0), (5, 2, 270.0))?;
    assert!(capture.battle.debug_set_weapon(0, WeaponKind::Homing));
    capture.step([FIRE, IDLE])?;
    capture.idle(HOMINGSTARTUPTIME as usize)?;
    let straight = missile(&capture, ProjectileKind::Homing)?;
    assert!(straight.homing_active);
    capture.idle(9)?;
    let turning = missile(&capture, ProjectileKind::Homing)?;
    assert!(turning.homing_active && turning.angle_deg > straight.angle_deg);
    assert!(turning.velocity.y > 0.0 && turning.position.y > straight.position.y);
    capture.save_frame(output, "09-gatling_homing-chase")
}

fn pixmap(width: u32, height: u32) -> Result<Pixmap> {
    Pixmap::new(width, height).ok_or_else(|| io::Error::other("invalid image dimensions").into())
}

fn side_by_side(reference: &Pixmap, capture: &Pixmap) -> Result<Pixmap> {
    const GAP: u32 = 12;
    let mut pair = pixmap(
        reference.width() + GAP + capture.width(),
        reference.height().max(capture.height()),
    )?;
    pair.fill(Color::from_rgba8(31, 32, 35, 255));
    for (x, image) in [(0, reference), (reference.width() + GAP, capture)] {
        pair.draw_pixmap(
            x as i32,
            0,
            image.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    Ok(pair)
}

fn save(output: &Path, name: &str, image: &Pixmap) -> Result<()> {
    let path = output.join(format!("{name}.png"));
    image
        .save_png(&path)
        .map_err(|error| format!("cannot save PNG {}: {error}", path.display()))?;
    println!("{}", path.display());
    Ok(())
}
