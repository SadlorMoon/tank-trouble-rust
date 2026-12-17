//! 零作弊确定性物理推演沙盘：仅供 `sim.wasm` 与 AI 前瞻搜索使用。
//!
//! 严格约束：
//! - 仅接受公开可见观测中的实体（隐身地雷 `opacity <= 0.0` 在此层强制忽略）；
//! - 使用固定中性沙盘 RNG 种子且关闭随机刷箱，绝不泄露实局 RNG 或隐藏信息；
//! - 物理步进与弹道反射 100% 复用 `tank_core::Battle::step_into` 与 `bullet::bounce_step`。

use crate::battle::{Battle, Hit, SimEvent};
use crate::bullet::{Bullet, BULLET_LIFETIME};
use crate::config::{BattleSettings, MAX_TANKS};
use crate::crate_pickup::{CrateReward, CrateSystem};
use crate::equipment::{Equipment, ToroPhase};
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

/// 零折点分配的轻量弹道结果，用于高频多角度扫射。
#[derive(Clone, Debug, PartialEq)]
pub struct BulletTraceHit {
    pub bounces: u32,
    pub ticks: u32,
    pub hit_tank: Option<TankId>,
    pub hit_shield: bool,
    pub expired: bool,
    pub end: [f64; 2],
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

    /// 预测一颗普通弹：在当前迷宫里，车不动、场上别的东西不管，只看这一颗。
    /// 用的就是实局普通弹的代码（`Bullet::advance`），所以护盾每次挡弹都会缩小、
    /// 挡满两次后收缩消失，离膛保护只在 `ticks_left` 为 250（刚开火）时才有。
    /// `ticks_left` 是这颗弹还剩的寿命（1..=250，观测里的同名字段）；它用完就停，
    /// 不会因为 `max_ticks` 更大而继续飞。`owner` 为空表示不属于任何车：谁都能打中。
    pub fn trace_bullet(
        &self,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        owner: Option<TankId>,
        max_ticks: u32,
    ) -> BulletTraceResult {
        self.trace_bullet_aged(x, y, vx, vy, owner, max_ticks, BULLET_LIFETIME)
    }

    /// 同 [`Self::trace_bullet`]，但这颗弹已经飞了一段：`ticks_left` 照观测填。
    #[allow(clippy::too_many_arguments)]
    pub fn trace_bullet_aged(
        &self,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        owner: Option<TankId>,
        max_ticks: u32,
        ticks_left: u32,
    ) -> BulletTraceResult {
        let max_ticks = max_ticks.clamp(1, BULLET_LIFETIME);
        let mut points = Vec::with_capacity(16);
        points.push([x, y]);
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
        let maze = self.battle.maze();
        let custom_teams = self.battle.custom_teams();
        let mut tanks = self.battle.tanks().to_vec();
        // 不属于任何车的弹：用一个不存在的车号，谁都能打中。
        let owner_id = owner.unwrap_or(TankId::MAX);
        let mut bullet =
            Bullet::from_sim(owner_id, Point::new(x, y), Point::new(vx, vy), ticks_left);
        let mut hits = Vec::new();
        let mut events = Vec::new();
        let mut bounces = 0u32;
        let mut hit_shield = false;
        let push = |points: &mut Vec<[f64; 2]>, p: Point| {
            if points.last() != Some(&[p.x, p.y]) {
                points.push([p.x, p.y]);
            }
        };
        for tick in 1..=max_ticks {
            // 实局每拍先更新护盾，再推进上一拍就有的普通弹。
            for tank in &mut tanks {
                let alive = tank.is_alive();
                tank.equipment.advance_shield(alive);
            }
            events.clear();
            let flying = bullet.advance_traced(
                maze,
                &mut tanks,
                &mut hits,
                &mut events,
                custom_teams.as_ref(),
                |p, wall| {
                    if wall {
                        bounces += 1;
                    } else {
                        hit_shield = true;
                    }
                    push(&mut points, p);
                },
            );
            if let Some(hit) = hits.first() {
                push(&mut points, bullet.position());
                return BulletTraceResult {
                    points,
                    bounces,
                    ticks: tick,
                    hit_tank: Some(hit.victim),
                    hit_shield,
                    expired: false,
                };
            }
            if !flying {
                push(&mut points, bullet.position());
                return BulletTraceResult {
                    points,
                    bounces,
                    ticks: tick,
                    hit_tank: None,
                    hit_shield,
                    expired: true,
                };
            }
        }
        push(&mut points, bullet.position());
        BulletTraceResult {
            points,
            bounces,
            ticks: max_ticks,
            hit_tank: None,
            hit_shield,
            expired: false,
        }
    }

    /// 轻量标量弹道推演：不分配折点 `Vec`，直接返回碰撞结果与终点。
    pub fn trace_bullet_hit(
        &self,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        owner: Option<TankId>,
        max_ticks: u32,
    ) -> BulletTraceHit {
        self.trace_bullet_aged_hit(x, y, vx, vy, owner, max_ticks, BULLET_LIFETIME)
    }

    /// 同 [`Self::trace_bullet_hit`]，支持为已飞行一段的子弹指定 `ticks_left`。
    #[allow(clippy::too_many_arguments)]
    pub fn trace_bullet_aged_hit(
        &self,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        owner: Option<TankId>,
        max_ticks: u32,
        ticks_left: u32,
    ) -> BulletTraceHit {
        let max_ticks = max_ticks.clamp(1, BULLET_LIFETIME);
        if !x.is_finite() || !y.is_finite() || !vx.is_finite() || !vy.is_finite() {
            return BulletTraceHit {
                bounces: 0,
                ticks: 0,
                hit_tank: None,
                hit_shield: false,
                expired: false,
                end: [x, y],
            };
        }
        let maze = self.battle.maze();
        let custom_teams = self.battle.custom_teams();
        let mut tanks = self.battle.tanks().to_vec();
        let owner_id = owner.unwrap_or(TankId::MAX);
        let mut bullet =
            Bullet::from_sim(owner_id, Point::new(x, y), Point::new(vx, vy), ticks_left);
        let mut hits = Vec::new();
        let mut events = Vec::new();
        let mut bounces = 0u32;
        let mut hit_shield = false;
        for tick in 1..=max_ticks {
            for tank in &mut tanks {
                let alive = tank.is_alive();
                tank.equipment.advance_shield(alive);
            }
            events.clear();
            let flying = bullet.advance_traced(
                maze,
                &mut tanks,
                &mut hits,
                &mut events,
                custom_teams.as_ref(),
                |_, wall| {
                    if wall {
                        bounces += 1;
                    } else {
                        hit_shield = true;
                    }
                },
            );
            if let Some(hit) = hits.first() {
                let pos = bullet.position();
                return BulletTraceHit {
                    bounces,
                    ticks: tick,
                    hit_tank: Some(hit.victim),
                    hit_shield,
                    expired: false,
                    end: [pos.x, pos.y],
                };
            }
            if !flying {
                let pos = bullet.position();
                return BulletTraceHit {
                    bounces,
                    ticks: tick,
                    hit_tank: None,
                    hit_shield,
                    expired: true,
                    end: [pos.x, pos.y],
                };
            }
        }
        let pos = bullet.position();
        BulletTraceHit {
            bounces,
            ticks: max_ticks,
            hit_tank: None,
            hit_shield,
            expired: false,
            end: [pos.x, pos.y],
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

#[cfg(test)]
mod bullet_preview_tests {
    use super::*;
    use crate::{Point, TankPose, WeaponKind};

    fn world(shields: [bool; 2], poses: [TankPose; 2], bullet: Option<SimBulletSpec>) -> SimWorld {
        let tank = |id: usize| SimTankSpec {
            id,
            pose: poses[id],
            alive: true,
            weapon: WeaponKind::Bullet,
            mines_left: 0,
            team: None,
            equipment: shields[id].then_some(SimEquipmentSpec::Shield {
                impacts_left: 2,
                wave_phase: 0,
            }),
            missile_launched: false,
            trigger_latched: false,
        };
        let spec = SimWorldSpec {
            phase: None,
            width: 5,
            height: 3,
            walls: Vec::new(),
            tick: 0,
            round: 1,
            max_bullets: 5,
            team_2v2: false,
            tanks: vec![tank(0), tank(1)],
            bullets: bullet.into_iter().collect(),
            projectiles: Vec::new(),
            mines: Vec::new(),
            lasers: Vec::new(),
            death_rays: Vec::new(),
            gatlings: Vec::new(),
            crates: Vec::new(),
        };
        SimWorld::from_spec(&spec).unwrap()
    }

    /// The preview must say what really happens to a lone bullet while the tanks stand
    /// still: shields wear down as they turn it, and only a fresh shot spares its owner.
    #[test]
    fn bullet_preview_matches_real_steps_with_shields_and_aged_bullets() {
        let s = 128.0;
        let speed = crate::bullet::BULLET_SPEED * s / 50.0;
        let mut seed = 12345u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 100_000) as f64 / 100_000.0
        };
        for case in 0..1500 {
            let mut pose = || {
                let at = Point::new((0.5 + next() * 4.0) * s, (0.5 + next() * 2.0) * s);
                TankPose::new(at, (next() * 36.0).floor() * 10.0)
            };
            let poses = [pose(), pose()];
            let shields = [case % 3 != 0, case % 2 == 0];
            let (start, velocity, ticks_left) = if case % 4 == 0 {
                let angle = poses[0].angle_deg.to_radians();
                let dir = Point::new(angle.sin(), -angle.cos());
                let muzzle = s * crate::bullet::BULLET_MUZZLE_OFFSET;
                let at = poses[0].position.offset(dir, muzzle);
                (
                    at,
                    Point::new(dir.x * speed, dir.y * speed),
                    BULLET_LIFETIME,
                )
            } else {
                let angle = next() * std::f64::consts::TAU;
                let at = Point::new((0.2 + next() * 4.6) * s, (0.2 + next() * 2.6) * s);
                (
                    at,
                    Point::new(angle.sin() * speed, -angle.cos() * speed),
                    120,
                )
            };
            let preview = world(shields, poses, None).trace_bullet_aged(
                start.x,
                start.y,
                velocity.x,
                velocity.y,
                Some(0),
                120,
                ticks_left,
            );
            let bullet = SimBulletSpec {
                owner: 0,
                position: start,
                velocity,
                ticks_left,
            };
            let mut real = world(shields, poses, Some(bullet));
            let mut outcome = None;
            for tick in 1..=120 {
                let hits = real.step_bytes(&[0, 0]).unwrap();
                if let Some(hit) = hits.first() {
                    outcome = Some((tick, hit.victim));
                    break;
                }
                if real.battle().bullets().is_empty() {
                    break;
                }
            }
            let predicted = preview.hit_tank.map(|victim| (preview.ticks, victim));
            assert_eq!(
                predicted, outcome,
                "case {case}: shields {shields:?}, ticks_left {ticks_left}"
            );
        }
    }

    #[test]
    fn bullet_preview_stops_when_the_bullet_runs_out_of_life() {
        let poses = [
            TankPose::new(Point::new(64.0, 64.0), 0.0),
            TankPose::new(Point::new(576.0, 320.0), 0.0),
        ];
        let preview = world([false, false], poses, None)
            .trace_bullet_aged(200.0, 200.0, 0.0, 0.0, None, 250, 7);
        assert_eq!(
            (preview.ticks, preview.expired, preview.hit_tank),
            (7, true, None)
        );
        let fresh =
            world([false, false], poses, None).trace_bullet(200.0, 200.0, 0.0, 0.0, None, 40);
        assert_eq!((fresh.ticks, fresh.expired), (40, false));
    }
}
