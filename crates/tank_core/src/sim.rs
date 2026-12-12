//! 零作弊确定性物理推演沙盘：仅供 `sim.wasm` 与 AI 前瞻搜索使用。
//!
//! 严格约束：
//! - 仅接受公开可见观测中的实体（隐身地雷 `opacity <= 0.0` 在此层强制忽略）；
//! - 使用固定中性沙盘 RNG 种子且关闭随机刷箱，绝不泄露实局 RNG 或隐藏信息；
//! - 物理步进与弹道反射 100% 复用 `tank_core::Battle::step_into` 与 `bullet::bounce_step`。

use crate::battle::{Battle, Hit, SimEvent};
use crate::bullet::{bounce_step, reflect, BULLET_LIFETIME, BULLET_SUBSTEPS};
use crate::config::{BattleSettings, MAX_TANKS};
use crate::crate_pickup::{CrateReward, CrateSystem};
use crate::equipment::{repulsion, Equipment, ToroPhase};
use crate::math::Point;
use crate::maze::Maze;
use crate::replay::decode_input;
use crate::snapshot::RenderSnapshot;
use crate::special::{ProjectileKind, SpecialWeapons};
use crate::tank::{Tank, TankId, TankInput, TankPose};
use crate::weapon::WeaponKind;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SimEquipmentSpec {
    Shield {
        impacts_left: usize,
        wave_phase: u32,
    },
    ElToro {
        phase: ToroPhase,
        impacts_left: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimTankSpec {
    pub id: TankId,
    pub pose: TankPose,
    pub alive: bool,
    pub weapon: WeaponKind,
    pub mines_left: u32,
    pub team: Option<u8>,
    pub equipment: Option<SimEquipmentSpec>,
    pub missile_launched: bool,
    pub trigger_latched: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimBulletSpec {
    pub owner: TankId,
    pub position: Point,
    pub velocity: Point,
    pub ticks_left: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimProjectileSpec {
    pub kind: ProjectileKind,
    pub owner: TankId,
    pub position: Point,
    pub velocity: Point,
    pub angle_deg: f64,
    pub homing_active: bool,
    pub homing_target: Option<TankId>,
    pub ticks_left: Option<u32>,
    pub opacity: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimMineSpec {
    pub owner: TankId,
    pub position: Point,
    pub angle_deg: f64,
    pub settled: bool,
    pub opacity: f64,
    pub deadly_delay: u32,
    pub armed: bool,
    pub detonation_left: Option<u32>,
    pub trigger_radius: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimLaserSpec {
    pub owner: TankId,
    pub points: Vec<Point>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimDeathRaySpec {
    pub owner: TankId,
    pub origin: Point,
    pub angle_deg: f64,
    pub charging: bool,
    pub phase_tick: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimGatlingSpec {
    pub owner: TankId,
    pub active: bool,
    pub spinning: bool,
    pub warmup_left: u32,
    pub shots_left: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimCrateSpec {
    pub position: Point,
    pub reward: CrateReward,
    pub landed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimWorldSpec {
    pub phase: Option<crate::RoundPhase>,
    pub width: u32,
    pub height: u32,
    pub walls: Vec<[f64; 4]>,
    pub tick: u64,
    pub round: u64,
    pub max_bullets: usize,
    pub team_2v2: bool,
    pub tanks: Vec<SimTankSpec>,
    pub bullets: Vec<SimBulletSpec>,
    pub projectiles: Vec<SimProjectileSpec>,
    pub mines: Vec<SimMineSpec>,
    pub lasers: Vec<SimLaserSpec>,
    pub death_rays: Vec<SimDeathRaySpec>,
    pub gatlings: Vec<SimGatlingSpec>,
    pub crates: Vec<SimCrateSpec>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BulletTraceResult {
    pub points: Vec<[f64; 2]>,
    pub bounces: u32,
    pub ticks: u32,
    pub hit_tank: Option<TankId>,
    pub hit_shield: bool,
    pub expired: bool,
}

#[derive(Clone, Debug)]
pub struct SimWorld {
    battle: Battle,
    hits_buf: Vec<Hit>,
    inputs_buf: Vec<TankInput>,
}

impl SimWorld {
    pub fn from_spec(spec: &SimWorldSpec) -> Result<Self, String> {
        if !(2..=MAX_TANKS).contains(&spec.tanks.len()) {
            return Err(format!(
                "sim requires 2..={MAX_TANKS} tanks, got {}",
                spec.tanks.len()
            ));
        }
        let maze = Maze::from_wall_segments(spec.width, spec.height, &spec.walls)
            .map_err(|e| format!("invalid maze geometry: {e}"))?;
        let scale = maze.scale();

        let mut sorted_tanks = spec.tanks.clone();
        sorted_tanks.sort_by_key(|t| t.id);

        let mut tanks = Vec::with_capacity(sorted_tanks.len());
        let mut has_custom_teams = false;
        let mut custom_teams = [0u8; MAX_TANKS];
        for (idx, t) in sorted_tanks.iter().enumerate() {
            let equip = match t.equipment {
                Some(SimEquipmentSpec::Shield {
                    impacts_left,
                    wave_phase,
                }) => Equipment::from_sim_shield(impacts_left, wave_phase),
                Some(SimEquipmentSpec::ElToro {
                    phase,
                    impacts_left,
                }) => Equipment::from_sim_toro(phase, impacts_left),
                None => Equipment::None,
            };
            if let Some(team) = t.team {
                has_custom_teams = true;
                if idx < MAX_TANKS {
                    custom_teams[idx] = team;
                }
            }
            tanks.push(Tank::from_sim(
                idx,
                t.pose,
                scale,
                t.alive,
                t.weapon,
                t.mines_left,
                equip,
                t.missile_launched,
                t.trigger_latched,
            ));
        }

        let bullets: Vec<crate::bullet::Bullet> = spec
            .bullets
            .iter()
            .filter(|b| b.owner < tanks.len())
            .map(|b| {
                crate::bullet::Bullet::from_sim(
                    b.owner,
                    b.position,
                    b.velocity,
                    if b.ticks_left == 0 {
                        BULLET_LIFETIME
                    } else {
                        b.ticks_left
                    },
                )
            })
            .collect();

        let crate_items: Vec<(Point, CrateReward, bool)> = spec
            .crates
            .iter()
            .map(|c| (c.position, c.reward, c.landed))
            .collect();
        let crates = CrateSystem::from_sim(&maze, &crate_items);

        let mut special = SpecialWeapons::new(tanks.len());
        for p in &spec.projectiles {
            if p.owner < tanks.len() {
                special.add_sim_projectile(
                    p.kind,
                    p.owner,
                    p.position,
                    p.velocity,
                    p.angle_deg,
                    p.homing_active,
                    p.homing_target,
                    p.ticks_left,
                    p.opacity,
                );
            }
        }
        for m in &spec.mines {
            if m.owner < tanks.len() && m.opacity > 0.0 {
                special.add_sim_mine(
                    m.owner,
                    m.position,
                    m.angle_deg,
                    m.settled,
                    m.opacity,
                    m.deadly_delay,
                    m.armed,
                    m.detonation_left,
                    m.trigger_radius,
                    &maze,
                );
            }
        }
        for l in &spec.lasers {
            if l.owner < tanks.len() {
                special.add_sim_laser(l.owner, l.points.clone(), scale);
            }
        }
        for r in &spec.death_rays {
            if r.owner < tanks.len() {
                special.add_sim_death_ray(
                    r.owner,
                    r.origin,
                    r.angle_deg,
                    r.charging,
                    r.phase_tick,
                    &maze,
                    &tanks,
                );
            }
        }
        for g in &spec.gatlings {
            if g.owner < tanks.len() {
                special.set_sim_gatling(g.owner, g.active, g.spinning, g.warmup_left, g.shots_left);
            }
        }
        special.refresh_aimers_for_sim(&maze, &tanks);

        let settings = BattleSettings {
            max_bullets: spec.max_bullets.clamp(1, 10),
            use_smooth_collision: true,
        };
        let teams_opt = has_custom_teams.then_some(custom_teams);
        let battle = Battle::from_sim_parts(
            maze,
            settings,
            spec.tick,
            spec.round,
            spec.team_2v2,
            teams_opt,
            tanks,
            bullets,
            crates,
            special,
            spec.phase,
        );
        let n = battle.tanks().len();
        Ok(Self {
            battle,
            hits_buf: Vec::with_capacity(n),
            inputs_buf: vec![TankInput::default(); n],
        })
    }

    pub fn battle(&self) -> &Battle {
        &self.battle
    }

    pub fn visible_snapshot(&self) -> RenderSnapshot {
        self.battle.snapshot().visible_for(None)
    }

    pub fn last_events(&self) -> &[SimEvent] {
        self.battle.last_events()
    }

    pub fn step_bytes(&mut self, input_bytes: &[u8]) -> Result<Vec<Hit>, String> {
        let n = self.battle.tanks().len();
        self.inputs_buf.clear();
        for i in 0..n {
            let b = input_bytes.get(i).copied().unwrap_or(0);
            self.inputs_buf.push(decode_input(b));
        }
        self.hits_buf.clear();
        self.battle
            .step_into(&self.inputs_buf, &mut self.hits_buf)
            .map_err(|e| format!("sim step failed: {e}"))?;
        Ok(self.hits_buf.clone())
    }

    /// 精确模拟一颗普通子弹在当前迷宫与当前活车状态下的反弹轨迹（与 `Bullet::advance` 逐子步同源）。
    pub fn trace_bullet(
        &self,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        owner: Option<TankId>,
        max_ticks: u32,
    ) -> BulletTraceResult {
        let max_ticks = max_ticks.clamp(1, BULLET_LIFETIME);
        let maze = self.battle.maze();
        let tanks = self.battle.tanks();
        let custom_teams = self.battle.custom_teams();
        let mut pos = Point::new(x, y);
        let mut step = Point::new(vx / BULLET_SUBSTEPS as f64, vy / BULLET_SUBSTEPS as f64);

        let mut points = Vec::with_capacity(16);
        points.push([pos.x, pos.y]);

        if !x.is_finite() || !y.is_finite() || !vx.is_finite() || !vy.is_finite() {
            return BulletTraceResult {
                points,
                bounces: 0,
                ticks: 0,
                hit_tank: None,
                hit_shield: false,
                expired: false,
            };
        }

        let mut bounces = 0u32;
        let mut hit_shield = false;
        let mut leaving_muzzle = owner.is_some();

        for tick in 1..=max_ticks {
            for _ in 0..BULLET_SUBSTEPS {
                let prev = pos;
                let bounced = bounce_step(maze, &mut pos, &mut step).is_some();
                if bounced {
                    bounces += 1;
                    leaving_muzzle = false;
                    if points.last() != Some(&[prev.x, prev.y]) {
                        points.push([prev.x, prev.y]);
                    }
                }
                for tank in tanks
                    .iter()
                    .filter(|t| t.is_alive() && t.equipment().is_some())
                {
                    if let Some((_, normal)) = repulsion(tank, pos, step, maze.scale())
                        .filter(|(time, _)| *time == 0.0)
                    {
                        step = reflect(step, normal);
                        hit_shield = true;
                        leaving_muzzle = false;
                        if points.last() != Some(&[pos.x, pos.y]) {
                            points.push([pos.x, pos.y]);
                        }
                    }
                }
            }
            for tank in tanks.iter().filter(|t| t.is_alive()) {
                let is_friendly = owner.is_some_and(|ow| {
                    crate::battle::same_team(custom_teams.as_ref(), tanks.len(), ow, tank.id())
                });
                let self_safe = owner == Some(tank.id()) && leaving_muzzle;
                if !is_friendly && !self_safe && tank.contains(pos) {
                    if points.last() != Some(&[pos.x, pos.y]) {
                        points.push([pos.x, pos.y]);
                    }
                    return BulletTraceResult {
                        points,
                        bounces,
                        ticks: tick,
                        hit_tank: Some(tank.id()),
                        hit_shield,
                        expired: false,
                    };
                }
            }
            leaving_muzzle = false;
        }

        if points.last() != Some(&[pos.x, pos.y]) {
            points.push([pos.x, pos.y]);
        }
        BulletTraceResult {
            points,
            bounces,
            ticks: max_ticks,
            hit_tank: None,
            hit_shield,
            expired: max_ticks >= BULLET_LIFETIME,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maze::Cell;

    #[test]
    fn maze_from_wall_segments_reconstructs_exact_maze() {
        let mut rng = crate::rng::SplitMix64::new(4399);
        let original = Maze::generate(
            crate::config::MazeOptions {
                width: 7,
                height: 5,
                open_dead_ends: false,
            },
            &mut rng,
        )
        .unwrap();
        let walls: Vec<[f64; 4]> = original
            .wall_segments()
            .iter()
            .map(|w| [w.start().x, w.start().y, w.end().x, w.end().y])
            .collect();
        let (w, h) = original.dimensions();
        let rebuilt = Maze::from_wall_segments(w, h, &walls).unwrap();
        assert_eq!(original, rebuilt);
    }

    #[test]
    fn sim_world_matches_real_battle_motion_and_bullet_ricochet() {
        let maze = Maze::from_passages(3, 2, &[(Cell::new(0, 0), Cell::new(1, 0))]).unwrap();
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
            TankPose::new(Point::new(1.5 * s, 0.5 * s), 270.0),
        ];
        let mut real = Battle::new_with_options(
            maze.clone(),
            BattleSettings::default().with_crates(crate::config::CrateSettings::new(0, 1.0)),
            &spawns,
        )
        .unwrap();

        let snap = real.snapshot();
        let walls: Vec<[f64; 4]> = snap
            .wall_segments()
            .iter()
            .map(|w| [w.start().x, w.start().y, w.end().x, w.end().y])
            .collect();
        let spec = SimWorldSpec {
            phase: None,
            width: 3,
            height: 2,
            walls,
            tick: 0,
            round: 1,
            max_bullets: 5,
            team_2v2: false,
            tanks: snap
                .tanks()
                .iter()
                .map(|t| SimTankSpec {
                    id: t.id,
                    pose: t.pose,
                    alive: t.alive,
                    weapon: t.weapon,
                    mines_left: t.mines_left,
                    team: None,
                    equipment: None,
                    missile_launched: false,
                    trigger_latched: false,
                })
                .collect(),
            bullets: Vec::new(),
            projectiles: Vec::new(),
            mines: Vec::new(),
            lasers: Vec::new(),
            death_rays: Vec::new(),
            gatlings: Vec::new(),
            crates: Vec::new(),
        };
        let mut sim = SimWorld::from_spec(&spec).unwrap();

        // points are geometric vertices, not one point per simulated tick.
        let short = sim.trace_bullet(2.5*s, 1.5*s, 1., 0., None, 5);
        assert_eq!((short.ticks, short.bounces, short.points.len()), (5, 0, 2));
        let bounce = sim.trace_bullet(2.5*s, 1.5*s, 0.1*s, 0., None, 24);
        assert!(bounce.bounces > 0);
        assert_eq!(bounce.points.len(), bounce.bounces as usize+2);

        // Step 10 ticks with identical inputs (P0 fires & drives forward, P1 turns left)
        for t in 0..10 {
            let b0 = if t == 0 { 0x11 } else { 0x01 };
            let b1 = 0x04;
            real.step(&[decode_input(b0), decode_input(b1)]).unwrap();
            sim.step_bytes(&[b0, b1]).unwrap();
        }
        let rs = real.snapshot();
        let ss = sim.visible_snapshot();
        assert_eq!(rs.tanks().len(), ss.tanks().len());
        for i in 0..2 {
            assert_eq!(rs.tanks()[i].pose, ss.tanks()[i].pose);
            assert_eq!(rs.tanks()[i].alive, ss.tanks()[i].alive);
        }
        assert_eq!(rs.bullets().len(), ss.bullets().len());
        for (rb, sb) in rs.bullets().iter().zip(ss.bullets().iter()) {
            assert_eq!(rb.position, sb.position);
            assert_eq!(rb.velocity, sb.velocity);
        }

        // Trace bullet straight East from P0 toward P1 -> must detect hit on tank 1!
        let p0 = ss.tanks()[0].pose.position;
        let spd = crate::bullet::BULLET_SPEED * (s / 50.0);
        let trace = sim.trace_bullet(p0.x + s * 0.28, p0.y, spd, 0.0, Some(0), 60);
        assert_eq!(trace.hit_tank, Some(1));
        assert!(trace.ticks > 0 && trace.ticks < 60);
    }
}
