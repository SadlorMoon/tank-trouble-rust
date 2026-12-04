//! Multi-frame visual audit for all 12 TankTrouble VFX categories in both
//! Classic (`dev`) and Arena (`dev-arena`) modes.

#![deny(unsafe_code)]
#![cfg(not(test))]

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
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tank_ai::LaikaStatus;
use tank_core::special::{
    DEATHRAYLIFETIME, DEATHRAYWARMUPTIME, HOMINGSTARTUPTIME, MINEDEADLY,
};
use tank_core::{
    Battle, BattleSettings, Cell, EquipmentKind, EquipmentSnapshot, Maze, ProjectileKind,
    RenderSnapshot, TankInput, TankPose, WeaponKind,
};
use tiny_skia::Pixmap;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const CLASSIC_SIZE: (usize, usize) = (998, (998 * HEIGHT + WIDTH / 2) / WIDTH);
const ARENA_SIZE: (usize, usize) = (1280, 678);

const IDLE: TankInput = TankInput {
    forward: false,
    backward: false,
    left: false,
    right: false,
    fire: false,
};
const FIRE: TankInput = TankInput { fire: true, ..IDLE };
const FWD: TankInput = TankInput {
    forward: true,
    ..IDLE
};

fn main() -> Result<()> {
    let mut output = PathBuf::from("target/vfx_audit");
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg.to_str() == Some("--out") {
            output = args.next().ok_or("missing --out PATH")?.into();
        }
    }
    fs::create_dir_all(output.join("classic"))?;
    fs::create_dir_all(output.join("arena"))?;

    for arena_mode in [false, true] {
        let dir = output.join(if arena_mode { "arena" } else { "classic" });
        scene_01_bullet(&dir, arena_mode)?;
        scene_02_laser(&dir, arena_mode)?;
        scene_03_frag(&dir, arena_mode)?;
        scene_04_gatling(&dir, arena_mode)?;
        scene_05_homing(&dir, arena_mode)?;
        scene_06_rc_missile(&dir, arena_mode)?;
        scene_07_death_ray(&dir, arena_mode)?;
        scene_08_mine(&dir, arena_mode)?;
        scene_09_el_toro(&dir, arena_mode)?;
        scene_10_shield(&dir, arena_mode)?;
        scene_11_crate(&dir, arena_mode)?;
        scene_12_destruction(&dir, arena_mode)?;
    }
    println!("VFX audit captures written to {}", output.display());
    Ok(())
}

struct Capture {
    battle: Battle,
    frame: Frame,
    snapshots: Snapshots,
    arena_mode: bool,
}

impl Capture {
    fn new(spawns_spec: &[(u32, u32, f64)], arena_mode: bool) -> Result<Self> {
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
        let spawns: Vec<TankPose> = spawns_spec
            .iter()
            .map(|&(x, y, angle)| TankPose::new(maze.cell_center(Cell::new(x, y)).unwrap(), angle))
            .collect();
        let battle = Battle::new(maze, BattleSettings::default(), &spawns)?;
        let snapshots = Snapshots::new(&battle);
        let mut frame = Frame::new()?;
        frame.set_arena_mode(arena_mode);
        let mut capture = Self {
            battle,
            frame,
            snapshots,
            arena_mode,
        };
        capture.refresh()?;
        Ok(capture)
    }

    fn size(&self) -> (usize, usize) {
        if self.arena_mode {
            ARENA_SIZE
        } else {
            CLASSIC_SIZE
        }
    }

    fn draw(&mut self) -> Result<()> {
        let size = self.size();
        self.frame.draw(
            self.snapshots.frame(1.0),
            false,
            if self.arena_mode {
                None
            } else {
                Some(LaikaStatus::Idle)
            },
            size,
        )?;
        Ok(())
    }

    fn refresh(&mut self) -> Result<()> {
        self.snapshots.refresh_sandbox(&self.battle);
        self.draw()
    }

    fn step(&mut self, inputs: &[TankInput]) -> Result<()> {
        self.battle.step(inputs)?;
        self.snapshots.advance(&self.battle);
        self.draw()
    }

    fn idle(&mut self, ticks: usize) -> Result<()> {
        let n = self.battle.tanks().len();
        let inputs = vec![IDLE; n];
        for _ in 0..ticks {
            self.step(&inputs)?;
        }
        Ok(())
    }

    fn snapshot(&self) -> &RenderSnapshot {
        self.snapshots.current()
    }

    fn save(&self, dir: &Path, name: &str) -> Result<()> {
        let (w, h) = self.size();
        let mut image = Pixmap::new(w as u32, h as u32)
            .ok_or_else(|| io::Error::other("pixmap alloc failed"))?;
        for (rgba, &rgb) in image
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.frame.pixels())
        {
            *rgba = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255];
        }
        let path = dir.join(format!("{name}.png"));
        image
            .save_png(&path)
            .map_err(|e| format!("save {}: {e}", path.display()))?;
        Ok(())
    }
}

fn scene_01_bullet(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(1, 1, 52.0), (5, 3, 270.0)], arena_mode)?;
    cap.step(&[FIRE, IDLE])?;
    cap.save(dir, "01_bullet_a_muzzle")?;
    cap.idle(18)?;
    cap.save(dir, "01_bullet_b_bounce")?;
    // Advance until bullet expires (poof smoke)
    for _ in 0..300 {
        cap.idle(1)?;
        if cap.snapshot().bullets().is_empty() {
            cap.idle(1)?;
            break;
        }
    }
    cap.save(dir, "01_bullet_c_poof")?;
    Ok(())
}

fn scene_02_laser(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(1, 2, 55.0), (5, 0, 200.0)], arena_mode)?;
    cap.battle.debug_set_weapon(0, WeaponKind::Laser);
    cap.battle.debug_set_weapon(1, WeaponKind::Laser);
    cap.idle(2)?;
    cap.save(dir, "02_laser_a_aimer")?;
    cap.step(&[FIRE, IDLE])?;
    cap.save(dir, "02_laser_b_beam_start")?;
    cap.idle(3)?;
    cap.save(dir, "02_laser_c_beam_mid")?;
    Ok(())
}

fn scene_03_frag(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(1, 1, 90.0), (5, 3, 270.0)], arena_mode)?;
    cap.battle.debug_set_weapon(0, WeaponKind::Frag);
    cap.step(&[FIRE, IDLE])?;
    cap.idle(8)?;
    cap.save(dir, "03_frag_a_flight")?;
    cap.step(&[FIRE, IDLE])?;
    cap.save(dir, "03_frag_b_burst")?;
    cap.idle(5)?;
    cap.save(dir, "03_frag_c_shrapnel")?;
    Ok(())
}

fn scene_04_gatling(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(1, 1, 90.0), (5, 3, 270.0)], arena_mode)?;
    cap.battle.debug_set_weapon(0, WeaponKind::Gatling);
    for _ in 0..24 {
        cap.step(&[FIRE, IDLE])?;
    }
    cap.save(dir, "04_gatling_a_burst")?;
    for _ in 0..10 {
        cap.step(&[FIRE, IDLE])?;
    }
    cap.save(dir, "04_gatling_b_stream")?;
    cap.idle(25)?;
    cap.save(dir, "04_gatling_c_poof")?;
    Ok(())
}

fn scene_05_homing(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(0, 1, 90.0), (5, 2, 270.0)], arena_mode)?;
    cap.battle.debug_set_weapon(0, WeaponKind::Homing);
    cap.step(&[FIRE, IDLE])?;
    cap.idle(2)?;
    cap.save(dir, "05_homing_a_launch")?;
    cap.idle(HOMINGSTARTUPTIME as usize)?;
    cap.save(dir, "05_homing_b_cruise")?;
    cap.idle(12)?;
    cap.save(dir, "05_homing_c_locked")?;
    Ok(())
}

fn scene_06_rc_missile(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(1, 1, 90.0), (6, 3, 270.0)], arena_mode)?;
    cap.battle.debug_set_weapon(0, WeaponKind::RcMissile);
    cap.step(&[FIRE, IDLE])?;
    cap.idle(2)?;
    cap.save(dir, "06_rc_a_launch")?;
    cap.idle(20)?;
    let steer = TankInput {
        right: true,
        ..IDLE
    };
    for _ in 0..6 {
        cap.step(&[steer, IDLE])?;
    }
    cap.save(dir, "06_rc_b_waves_turn")?;
    cap.idle(8)?;
    cap.save(dir, "06_rc_c_waves_mid")?;
    Ok(())
}

fn scene_07_death_ray(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(1, 1, 90.0), (5, 2, 270.0)], arena_mode)?;
    cap.battle.debug_set_weapon(0, WeaponKind::DeathRay);
    cap.step(&[FIRE, IDLE])?;
    cap.idle((DEATHRAYWARMUPTIME - 2) as usize)?;
    cap.save(dir, "07_deathray_a_charge")?;
    cap.idle(4)?;
    cap.save(dir, "07_deathray_b_pulse")?;
    cap.idle((DEATHRAYLIFETIME - 2) as usize)?;
    cap.save(dir, "07_deathray_c_fade")?;
    Ok(())
}

fn scene_08_mine(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(3, 2, 90.0), (1, 2, 90.0)], arena_mode)?;
    cap.battle.debug_set_weapon(0, WeaponKind::Mine);
    cap.step(&[FIRE, IDLE])?;
    for _ in 0..6 {
        cap.step(&[FWD, IDLE])?;
    }
    cap.save(dir, "08_mine_a_place")?;
    cap.idle((MINEDEADLY - 10) as usize)?;
    cap.save(dir, "08_mine_b_blink")?;
    cap.idle(15)?;
    // Drive tank 1 onto mine to trigger warning & detonation
    let mut saved_warn = false;
    for _ in 0..55 {
        cap.step(&[IDLE, FWD])?;
        if !saved_warn
            && cap
                .snapshot()
                .mines()
                .iter()
                .any(|m| m.detonation_left.is_some())
        {
            cap.save(dir, "08_mine_c_warn")?;
            saved_warn = true;
        }
        if cap
            .snapshot()
            .projectiles()
            .iter()
            .any(|p| p.kind == ProjectileKind::Fragment)
        {
            cap.save(dir, "08_mine_d_detonate")?;
            break;
        }
    }
    Ok(())
}

fn scene_09_el_toro(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(1, 1, 90.0), (5, 1, 270.0)], arena_mode)?;
    cap.battle.set_equipment(0, Some(EquipmentKind::ElToro));
    cap.idle(2)?;
    // Fire triggers El Toro charging (snort!)
    cap.step(&[FIRE, IDLE])?;
    cap.idle(2)?;
    cap.save(dir, "09_toro_a_snort")?;
    // Advance into running phase + enemy fires bullet into horns
    let mut saved_run = false;
    let mut fired_enemy = false;
    for _ in 0..35 {
        let is_running = cap.snapshot().equipment().iter().any(|e| {
            matches!(
                e,
                EquipmentSnapshot::ElToro {
                    phase: tank_core::ToroPhase::Running { .. },
                    ..
                }
            )
        });
        let enemy_in = if is_running && !fired_enemy {
            fired_enemy = true;
            FIRE
        } else {
            IDLE
        };
        cap.step(&[IDLE, enemy_in])?;
        if is_running && !saved_run {
            cap.idle(4)?;
            cap.save(dir, "09_toro_b_charge_trail")?;
            saved_run = true;
        }
    }
    cap.save(dir, "09_toro_c_post")?;
    Ok(())
}

fn scene_10_shield(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(4, 1, 90.0), (2, 1, 90.0)], arena_mode)?;
    cap.battle.set_equipment(0, Some(EquipmentKind::Shield));
    cap.idle(37)?;
    cap.save(dir, "10_shield_a_idle")?;
    cap.step(&[IDLE, FIRE])?;
    for _ in 0..30 {
        if cap.snapshot().equipment().iter().any(|item| {
            matches!(
                item,
                EquipmentSnapshot::Shield {
                    impacts_left: 1,
                    ..
                }
            )
        }) {
            cap.save(dir, "10_shield_b_hit")?;
            cap.idle(3)?;
            cap.save(dir, "10_shield_c_ripple")?;
            break;
        }
        cap.idle(1)?;
    }
    Ok(())
}

fn scene_11_crate(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(1, 1, 90.0), (5, 3, 270.0)], arena_mode)?;
    for _ in 0..5 {
        cap.battle.debug_spawn_crate();
    }
    cap.refresh()?;
    cap.idle(2)?;
    cap.save(dir, "11_crate_a_drop")?;
    cap.idle(16)?;
    cap.save(dir, "11_crate_b_land")?;
    Ok(())
}

fn scene_12_destruction(dir: &Path, arena_mode: bool) -> Result<()> {
    let mut cap = Capture::new(&[(3, 1, 270.0), (2, 1, 180.0)], arena_mode)?;
    cap.step(&[FIRE, IDLE])?;
    for _ in 0..25 {
        if !cap.snapshot().tanks()[1].alive {
            break;
        }
        cap.idle(1)?;
    }
    cap.save(dir, "12_destruct_a_boom")?;
    cap.idle(6)?;
    cap.save(dir, "12_destruct_b_debris")?;
    Ok(())
}
