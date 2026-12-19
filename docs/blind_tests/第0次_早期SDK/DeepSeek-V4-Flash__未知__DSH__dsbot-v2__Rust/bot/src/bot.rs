//! Tank Trouble 4399 main bot brain.
#![allow(dead_code)]

use std::collections::HashMap;

use crate::geom::*;
use crate::maze::Maze;
use crate::protocol::*;
use crate::sim::*;

const AIM_TICKS: usize = 150;
const THREAT_TICKS: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreatKind {
    Bullet,
    Fragment,
    Homing,
    Frag,
    DeathRay,
    Mine,
    Virtual,
}

#[derive(Clone, Debug)]
pub struct Threat {
    pub path: Vec<(V2, V2)>,
    pub owner: usize,
    pub kind: ThreatKind,
}

impl Threat {
    pub fn min_clearance(&self, p: V2, radius: f64) -> (f64, usize) {
        let mut best = (f64::INFINITY, 0usize);
        for (i, (a, b)) in self.path.iter().enumerate() {
            let d = dist_point_seg(p, *a, *b) - radius;
            if d < best.0 {
                best = (d, i);
            }
        }
        best
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CombatShot {
    pub angle: f64,
    pub score: f64,
    pub hit_tick: usize,
    pub aligned: bool,
    /// firing angle currently in line with a valid shot
    pub current_hit: bool,
    pub current_tick: usize,
}

#[derive(Clone, Debug)]
pub struct EnemyMemory {
    pub pos: V2,
    pub angle: f64,
    pub weapon: String,
    pub vel: V2,
    pub last_tick: u64,
}

#[derive(Clone, Debug)]
pub struct Params {
    pub fire_range: f64,
    pub fire_angle: f64,
    pub fire_cooldown: u32,
    pub evade_eta: usize,
    pub evade_clear: f64,
    pub beam_depth: usize,
    pub beam_width: usize,
    pub progress_w: f64,
    pub charge: bool,
    pub stand_shoot: bool,
    pub wall_margin: f64,
    pub self_strict: bool,
    pub max_live: usize,
}

fn env_f(key: &str, def: f64) -> f64 {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(def)
}
fn env_u(key: &str, def: usize) -> usize {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(def)
}
fn env_b(key: &str, def: bool) -> bool {
    std::env::var(key)
        .ok()
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(def)
}

impl Params {
    pub fn from_env() -> Params {
        Params {
            fire_range: env_f("TT_FIRE_RANGE", 2.8),
            fire_angle: env_f("TT_FIRE_ANGLE", 4.0),
            fire_cooldown: env_u("TT_FIRE_CD", 1) as u32,
            evade_eta: env_u("TT_EVADE_ETA", 28),
            evade_clear: env_f("TT_EVADE_CLEAR", 7.0),
            beam_depth: env_u("TT_BEAM_DEPTH", 12),
            beam_width: env_u("TT_BEAM_WIDTH", 80),
            progress_w: env_f("TT_PROGRESS_W", 2.0),
            charge: env_b("TT_CHARGE", true),
            stand_shoot: env_b("TT_STAND_SHOOT", true),
            wall_margin: env_f("TT_WALL_MARGIN", 5.0),
            self_strict: env_b("TT_SELF_STRICT", false),
            max_live: env_u("TT_MAX_LIVE", 5),
        }
    }
}

pub struct Bot {
    pub dbg: String,
    pub params: Params,
    logging: bool,
    maze: Option<Maze>,
    maze_hash: u64,
    round: u64,
    prev_fire: bool,
    enemy_mem: HashMap<usize, EnemyMemory>,
    my_mines: Vec<(V2, u64)>,
    last_pos: V2,
    stuck: u32,
    crate_goal: Option<V2>,
    nav_goal: V2,
    last_throttle: i8,
    last_turn: i8,
    fire_toggle: bool,
    fire_cooldown: u32,
    phase_tick: u64,
}

fn maze_hash_of(m: &MazeObs) -> u64 {
    let mut hash = 1469598103934665603u64;
    for &[x1, y1, x2, y2] in &m.walls {
        for v in [x1, y1, x2, y2] {
            hash ^= v.to_bits();
            hash = hash.wrapping_mul(1099511628211);
        }
    }
    hash ^ ((m.width as u64) << 32) ^ (m.height as u64) ^ m.scale.to_bits()
}

impl Bot {
    pub fn new() -> Self {
        Bot {
            dbg: String::new(),
            params: Params::from_env(),
            logging: std::env::var("TT_LOG").is_ok(),
            maze: None,
            maze_hash: 0,
            round: u64::MAX,
            prev_fire: false,
            enemy_mem: HashMap::new(),
            my_mines: Vec::new(),
            last_pos: V2::default(),
            stuck: 0,
            crate_goal: None,
            nav_goal: V2::default(),
            last_throttle: 0,
            last_turn: 0,
            fire_toggle: false,
            fire_cooldown: 0,
            phase_tick: 0,
        }
    }

    fn idle(&mut self) -> BotAction {
        self.prev_fire = false;
        BotAction::default()
    }

    fn reset_round(&mut self, obs: &TickObservation, me: &MeObs) {
        self.round = obs.round;
        self.enemy_mem.clear();
        self.my_mines.clear();
        self.prev_fire = false;
        self.crate_goal = None;
        self.last_pos = V2::new(me.x, me.y);
        self.stuck = 0;
        self.fire_toggle = false;
        self.fire_cooldown = 0;
        self.phase_tick = 0;
    }

    pub fn decide(&mut self, obs: &TickObservation) -> BotAction {
        let me = &obs.me;
        if !me.alive {
            return self.idle();
        }
        if obs.phase != "playing" && obs.phase != "aftermath" {
            return self.idle();
        }
        let h = maze_hash_of(&obs.maze);
        let need_maze = self
            .maze
            .as_ref()
            .map(|m| m.hash != h)
            .unwrap_or(true);
        if need_maze {
            self.maze = Some(Maze::from_obs(&obs.maze));
            self.maze_hash = h;
            self.reset_round(obs, me);
        } else if self.round != obs.round {
            self.reset_round(obs, me);
        }
        self.phase_tick += 1;
        let maze = self.maze.as_ref().unwrap();
        let scale = maze.scale;
        let phys = Phys::new(scale, me.tank_scale);
        let my_pos = V2::new(me.x, me.y);
        let my_angle = me.angle;

        if obs.phase == "aftermath" {
            // Round is decided: survive incoming / own ricochets until reset.
            let threats = self.build_threats(obs, &phys, maze, my_pos, my_angle, me.id, &[], &[]);
            let (cx, cy) = maze.cell_of(my_pos);
            let goal = maze.cell_center(cx, cy);
            let (turn, throttle) = self.dodge_beam(
                &phys, maze, my_pos, my_angle, &threats, goal, my_angle, my_angle,
            );
            return BotAction {
                forward: throttle > 0,
                backward: throttle < 0,
                left: turn < 0,
                right: turn > 0,
                fire: false,
                thought: Some("aftermath".to_string()),
            };
        }

        // --- update enemy memory -------------------------------------------------
        for t in &obs.tanks {
            if t.id == me.id || !t.alive {
                continue;
            }
            let v = match self.enemy_mem.get(&t.id) {
                Some(m) => V2::new(t.x - m.pos.x, t.y - m.pos.y),
                None => V2::default(),
            };
            self.enemy_mem.insert(
                t.id,
                EnemyMemory {
                    pos: V2::new(t.x, t.y),
                    angle: t.angle,
                    weapon: t.weapon.clone(),
                    vel: v,
                    last_tick: obs.tick,
                },
            );
        }

        // --- teams ---------------------------------------------------------------
        let my_team = me.team;
        let mut enemies: Vec<TankObs> = Vec::new();
        let mut mates: Vec<TankObs> = Vec::new();
        for t in &obs.tanks {
            if t.id == me.id || !t.alive {
                continue;
            }
            let same = match (my_team, t.team) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
            if same {
                mates.push(t.clone());
            } else {
                enemies.push(t.clone());
            }
        }
        if enemies.is_empty() {
            return self.idle();
        }
        // Sort by distance, but prefer enemies in front for targeting.
        enemies.sort_by(|a, b| {
            let da = (a.x - me.x).hypot(a.y - me.y);
            let db = (b.x - me.x).hypot(b.y - me.y);
            da.total_cmp(&db)
        });

        // --- own mines -----------------------------------------------------------
        for m in &obs.mines {
            if m.owner == me.id {
                let mp = V2::new(m.x, m.y);
                if !self.my_mines.iter().any(|(p, _)| p.dist(mp) < 5.0) {
                    self.my_mines.push((mp, obs.tick));
                }
            }
        }
        self.my_mines.retain(|(_, t)| obs.tick.saturating_sub(*t) < 420);

        // --- movement stats ------------------------------------------------------
        if my_pos.dist(self.last_pos) < 0.25 * phys.tank_speed {
            self.stuck = self.stuck.saturating_add(1);
        } else {
            self.stuck = 0;
        }
        self.last_pos = my_pos;

        // --- threats -------------------------------------------------------------
        let threats = self.build_threats(
            obs, &phys, maze, my_pos, my_angle, me.id, &mates, &enemies,
        );
        let tank_r = (phys.chassis_l * phys.chassis_l + phys.chassis_w * phys.chassis_w).sqrt()
            + phys.bullet_r
            + 0.6;
        let mut worst = (f64::INFINITY, 0usize);
        let mut worst_desc = (usize::MAX, ThreatKind::Bullet);
        let mut worst_start = V2::default();
        for th in &threats {
            let c = th.min_clearance(my_pos, tank_r);
            if c.0 < worst.0 {
                worst = c;
                worst_desc = (th.owner, th.kind);
                worst_start = th.path.first().map(|p| p.0).unwrap_or_default();
            }
        }
        let imminent = (worst.0 < self.params.evade_clear && worst.1 < self.params.evade_eta)
            || (worst.0 < self.params.evade_clear * 1.8 && worst.1 < self.params.evade_eta / 2)
            || (worst.0 < 0.0 && worst.1 < self.params.evade_eta + 4);
        let caution = worst.0 < 22.0 && worst.1 < 28;

        // --- goal ----------------------------------------------------------------
        let (goal, goal_kind) =
            self.choose_goal(obs, maze, &phys, &enemies, &mates, my_pos);
        self.nav_goal = goal;
        let waypoint = maze.next_waypoint(my_pos, goal, phys.chassis_w, 2.2);
        let nav_heading = wp_angle(my_pos, waypoint);

        // --- combat --------------------------------------------------------------
        let need_combat = my_pos.dist(V2::new(enemies[0].x, enemies[0].y)) < 6.0 * scale
            || matches!(
                me.weapon.as_str(),
                "laser" | "death_ray" | "gatling" | "frag" | "homing" | "remote" | "mine"
            );
        let combat = if need_combat {
            self.choose_combat(
                obs, &phys, maze, my_pos, my_angle, &enemies, &mates, &threats,
            )
        } else {
            None
        };

        // --- movement ------------------------------------------------------------
        let (mut turn, mut throttle) = if imminent {
            self.dodge_beam(
                &phys,
                maze,
                my_pos,
                my_angle,
                &threats,
                goal,
                nav_heading,
                combat.map(|c| c.angle).unwrap_or(nav_heading),
            )
        } else {
            self.tactical_move(
                obs, &phys, maze, my_pos, my_angle, nav_heading, goal,
                combat.as_ref(), &enemies, caution,
            )
        };

        // --- weapon / fire -------------------------------------------------------
        let (mut fire, wthought) = self.weapon_action(
            obs, &phys, maze, my_pos, my_angle, &enemies, &mates, combat.as_ref(),
            &threats, imminent,
        );

        // rising-edge handling
        if me.weapon == "gatling" {
            if me.gatling.active || me.gatling.spinning {
                fire = !imminent;
            }
        } else {
            let cooling = self.fire_cooldown > 0;
            if cooling {
                self.fire_cooldown -= 1;
            }
            if fire && (self.prev_fire || cooling) {
                fire = false;
            }
            if fire && me.weapon == "bullet" && me.live_bullets >= me.max_bullets {
                fire = false;
            }
            if fire {
                self.fire_cooldown = self.params.fire_cooldown;
            }
        }
        // To fire safely, stand still for the shot tick: the projectile spawns at the
        // muzzle and the hull must not rotate/back into it.
        if self.params.stand_shoot && fire && !imminent && (turn != 0 || throttle != 0) {
            turn = 0;
            throttle = 0;
        }
        // Never fire on a tick in which the hull rotates or backs up.
        if fire
            && (turn != 0 || throttle < 0)
            && matches!(
                me.weapon.as_str(),
                "bullet" | "frag" | "homing" | "remote" | "mine"
            )
        {
            fire = false;
        }
        self.prev_fire = fire;
        self.last_turn = turn;
        self.last_throttle = throttle;

        let thought = if imminent {
            format!("EVADE {}", wthought)
        } else {
            format!("{} {}", goal_kind, wthought)
        };
        if self.logging {
            let e0 = &enemies[0];
            let ep0 = V2::new(e0.x, e0.y);
            let dist0 = my_pos.dist(ep0);
            let ev0 = self.enemy_mem.get(&e0.id).map(|m| m.vel).unwrap_or_default();
            let mut tl = dist0 / phys.bullet_speed.max(1e-9);
            let mut lp = ep0;
            for _ in 0..3 {
                lp = ep0.add(ev0.mul(tl));
                tl = my_pos.dist(lp) / phys.bullet_speed.max(1e-9);
            }
            let lead_err = angle_diff(my_angle, lp.sub(my_pos).angle()).abs();
            let los0 = maze.line_clear_margin(my_pos, ep0, phys.bullet_r + 1.0);
            let mclear = maze.line_clear_margin(my_pos, phys.muzzle_pos(my_pos, my_angle), 0.6);
            let safe0 = self.direct_shot_safe(&phys, maze, my_pos, my_angle, &enemies);
            let live = me.live_bullets;
            self.dbg = format!(
                "mode={} wo={} wk={:?} wc={:.1} we={} ws={:.0},{:.0} n={} cang={:.0} ct={} ch={} cs={:.0} fire={} w={} d={:.0} le={:.0} tl={:.0} los={} mc={} sf={} lv={}",
                if imminent { "evade" } else { goal_kind },
                worst_desc.0,
                worst_desc.1,
                worst.0,
                worst.1,
                worst_start.x,
                worst_start.y,
                threats.len(),
                combat.map(|c| c.angle).unwrap_or(-1.0),
                combat.map(|c| c.hit_tick).unwrap_or(0),
                combat.map(|c| c.current_hit).unwrap_or(false),
                combat.map(|c| c.score).unwrap_or(0.0),
                fire,
                wthought,
                dist0,
                lead_err,
                tl,
                los0,
                mclear,
                safe0,
                live
            );
        }
        BotAction {
            forward: throttle > 0,
            backward: throttle < 0,
            left: turn < 0,
            right: turn > 0,
            fire,
            thought: Some(thought.chars().take(48).collect()),
        }
    }

    // ======================= threats =========================================
    fn build_threats(
        &self,
        obs: &TickObservation,
        phys: &Phys,
        maze: &Maze,
        my_pos: V2,
        my_angle: f64,
        my_id: usize,
        mates: &[TankObs],
        enemies: &[TankObs],
    ) -> Vec<Threat> {
        let mut threats = Vec::with_capacity(16);
        let wall_r = phys.bullet_wall_r(maze);
        for b in &obs.bullets {
            let v = V2::new(b.vx, b.vy);
            if v.len() < 1e-6 {
                continue;
            }
            let mut p = V2::new(b.x, b.y);
            let mut v = v;
            let mut path = Vec::with_capacity(THREAT_TICKS);
            for _ in 0..THREAT_TICKS {
                let (np, nv) = advance_bullet(maze, p, v, wall_r);
                path.push((p, np));
                p = np;
                v = nv;
            }
            threats.push(Threat {
                path,
                owner: b.owner,
                kind: ThreatKind::Bullet,
            });
        }
        for pr in &obs.projectiles {
            let v = V2::new(pr.vx, pr.vy);
            if v.len() < 1e-6 {
                continue;
            }
            let kind = match pr.kind.as_str() {
                "fragment" => ThreatKind::Fragment,
                "homing" => ThreatKind::Homing,
                "frag" => ThreatKind::Frag,
                _ => ThreatKind::Bullet,
            };
            let is_homing_at_me = pr.kind == "homing" && pr.target == Some(my_id) && pr.armed;
            let mut p = V2::new(pr.x, pr.y);
            let mut v = v;
            let mut path = Vec::with_capacity(THREAT_TICKS);
            for _ in 0..THREAT_TICKS {
                let (np, nv) = if is_homing_at_me {
                    let want = my_pos.sub(p).norm().mul(phys.bullet_speed);
                    let blend = 0.35;
                    let nv = V2::new(
                        v.x * (1.0 - blend) + want.x * blend,
                        v.y * (1.0 - blend) + want.y * blend,
                    );
                    let nv = if nv.len() > 1e-9 {
                        nv.norm().mul(phys.bullet_speed)
                    } else {
                        v
                    };
                    (p.add(nv), nv)
                } else if kind == ThreatKind::Fragment {
                    (p.add(v), v)
                } else {
                    advance_bullet(maze, p, v, wall_r)
                };
                path.push((p, np));
                p = np;
                v = nv;
            }
            threats.push(Threat {
                path,
                owner: pr.owner,
                kind,
            });
        }
        for dr in &obs.death_rays {
            if dr.owner == my_id {
                continue;
            }
            let origin = V2::new(dr.origin[0], dr.origin[1]);
            let dir = angle_vec(dr.angle);
            let end = origin.add(dir.mul(4000.0));
            let path = vec![(origin, end); THREAT_TICKS];
            threats.push(Threat {
                path,
                owner: dr.owner,
                kind: ThreatKind::DeathRay,
            });
        }
        for m in &obs.mines {
            if m.owner == my_id && !m.armed && !m.countdown {
                continue;
            }
            if !m.armed && !m.countdown {
                continue;
            }
            let mp = V2::new(m.x, m.y);
            if mp.dist(my_pos) > 3.0 * maze.scale {
                continue;
            }
            let r = 1.5 * maze.scale;
            let path: Vec<(V2, V2)> = (0..THREAT_TICKS)
                .map(|_| (mp.add(V2::new(r, 0.0)), mp.add(V2::new(-r, 0.0))))
                .collect();
            threats.push(Threat {
                path,
                owner: m.owner,
                kind: ThreatKind::Mine,
            });
        }
        // Virtual enemy bullets: enemy looking at us with clear line.
        for e in enemies {
            let ep = V2::new(e.x, e.y);
            let to = my_pos.sub(ep);
            if to.len() < 1e-6 {
                continue;
            }
            let aim_err = angle_diff(e.angle, to.angle()).abs();
            let clear = maze.line_clear_margin(ep, my_pos, phys.bullet_r + 1.0);
            if aim_err <= 10.5 && (clear || e.weapon == "death_ray") {
                let start = phys.muzzle_pos(ep, e.angle);
                let mut p = start;
                let mut v = angle_vec(e.angle).mul(phys.bullet_speed);
                let mut path = Vec::with_capacity(THREAT_TICKS);
                for _ in 0..THREAT_TICKS {
                    let (np, nv) = advance_bullet(maze, p, v, wall_r);
                    path.push((p, np));
                    p = np;
                    v = nv;
                }
                threats.push(Threat {
                    path,
                    owner: e.id,
                    kind: ThreatKind::Virtual,
                });
            }
        }
        let _ = mates;
        threats
    }

    // ======================= goal ============================================
    fn choose_goal(
        &self,
        obs: &TickObservation,
        maze: &Maze,
        phys: &Phys,
        enemies: &[TankObs],
        mates: &[TankObs],
        my_pos: V2,
    ) -> (V2, &'static str) {
        let me = &obs.me;
        let e = &enemies[0];
        let ep = V2::new(e.x, e.y);
        let dist_e = my_pos.dist(ep);
        let mut best_crate: Option<(V2, f64)> = None;
        if me.weapon == "bullet" || me.equipment.is_none() {
            for c in &obs.crates {
                if !c.landed || (c.weapon.is_none() && c.equip.is_none()) {
                    continue;
                }
                let cp = V2::new(c.x, c.y);
                if !maze.in_bounds(cp, 1.0) {
                    continue;
                }
                let d = my_pos.dist(cp);
                let de = ep.dist(cp);
                if de + 2.0 * maze.scale < d {
                    continue;
                }
                let mut score = d;
                if c.equip.is_some() {
                    score -= 0.7 * maze.scale;
                }
                if me.weapon == "bullet" && c.weapon.is_some() {
                    score -= 1.4 * maze.scale;
                }
                if me.weapon == "bullet" && c.equip.is_some() {
                    score -= 0.5 * maze.scale;
                }
                if best_crate.map(|(_, s)| score < s).unwrap_or(true) {
                    best_crate = Some((cp, score));
                }
            }
        }
        let los = maze.line_clear_margin(my_pos, ep, phys.bullet_r);
        if let Some((cp, _)) = best_crate {
            if !(dist_e < 2.6 * maze.scale && los) {
                return (cp, "crate");
            }
        }

        let preferred = match me.weapon.as_str() {
            "gatling" | "frag" => 1.4 * maze.scale,
            "laser" | "death_ray" => 2.2 * maze.scale,
            "homing" => 3.0 * maze.scale,
            "remote" => 2.0 * maze.scale,
            _ => 1.15 * maze.scale,
        };
        if dist_e > preferred {
            return (ep, "hunt");
        }
        if self.params.charge {
            return (ep, "charge");
        }
        if dist_e < 0.4 * maze.scale {
            let away = my_pos.add(my_pos.sub(ep).norm().mul(1.5 * maze.scale));
            if maze.in_bounds(away, 2.0) {
                return (away, "retreat");
            }
        }
        // Close-range orbit: small radius around the enemy.
        let to = my_pos.sub(ep);
        let side = if (obs.tick / 50) % 2 == 0 { 1.0 } else { -1.0 };
        let tangent = V2::new(-to.y, to.x).norm().mul(side * 0.7 * maze.scale);
        let orbit = ep.add(to.norm().mul(preferred)).add(tangent);
        if maze.in_bounds(orbit, 1.5) {
            return (orbit, "orbit");
        }
        let (cx, cy) = maze.cell_of(my_pos);
        (maze.cell_center(cx, cy), "hold")
    }

    // ======================= combat ==========================================
    #[allow(clippy::too_many_arguments)]
    fn choose_combat(
        &self,
        obs: &TickObservation,
        phys: &Phys,
        maze: &Maze,
        my_pos: V2,
        my_angle: f64,
        enemies: &[TankObs],
        mates: &[TankObs],
        threats: &[Threat],
    ) -> Option<CombatShot> {
        let me = &obs.me;
        if me.control_locked {
            return None;
        }
        let e0 = &enemies[0];
        let ep = V2::new(e0.x, e0.y);
        let mem = self.enemy_mem.get(&e0.id);
        let vel = mem.map(|m| m.vel).unwrap_or_default();

        // Prediction: continue motion along current velocity with wall stopping.
        let mut preds: Vec<Vec<V2>> = Vec::new();
        for e in enemies {
            let v0 = if e.id == e0.id {
                vel
            } else {
                self.enemy_mem
                    .get(&e.id)
                    .map(|m| m.vel)
                    .unwrap_or_default()
            };
            let mut v = v0;
            let mut p = V2::new(e.x, e.y);
            let mut arr = Vec::with_capacity(AIM_TICKS);
            let mut cand = Vec::new();
            for t in 0..AIM_TICKS {
                arr.push(p);
                if t < 24 && v.len() > 0.2 {
                    let step = if t < 12 { v } else { v.mul(0.75) };
                    let np = p.add(step);
                    if !tank_hits_walls(maze, phys, np, e.angle, &mut cand) {
                        p = np;
                    } else {
                        v = V2::default();
                    }
                }
            }
            preds.push(arr);
        }

        // Laser: read the aimer directly.
        if me.weapon == "laser" {
            if let Some(pts) = &me.my_aimer {
                for seg in pts.windows(2) {
                    let a = V2::new(seg[0][0], seg[0][1]);
                    let b = V2::new(seg[1][0], seg[1][1]);
                    let mut hit = false;
                    for e in enemies {
                        if dist_point_seg(V2::new(e.x, e.y), a, b) < phys.chassis_w + 2.5 {
                            hit = true;
                        }
                    }
                    if hit {
                        return Some(CombatShot {
                            angle: my_angle,
                            score: 600.0,
                            hit_tick: 1,
                            aligned: true,
                            current_hit: true,
                            current_tick: 1,
                        });
                    }
                }
            }
        }

        let wall_r = phys.bullet_wall_r(maze);
        let self_obb = phys.hit_obb(my_pos, my_angle);
        // Lead the enemy using its estimated velocity.
        let e_vel = mem.map(|m| m.vel).unwrap_or_default();
        let direct_ang = {
            let mut t = my_pos.dist(ep) / phys.bullet_speed.max(1e-9);
            let mut p = ep;
            for _ in 0..3 {
                p = ep.add(e_vel.mul(t));
                t = my_pos.dist(p) / phys.bullet_speed.max(1e-9);
            }
            p.sub(my_pos).angle()
        };
        let direct_los = maze.line_clear_margin(my_pos, ep, phys.bullet_r + 1.0);
        let mut shots: Vec<CombatShot> = Vec::new();
        for step in 0..36 {
            let ang = step as f64 * 10.0;
            let bearing_err0 = angle_diff(ang, direct_ang).abs();
            if direct_los && bearing_err0 > 26.0 {
                continue;
            }
            let muzzle = phys.muzzle_pos(my_pos, ang);
            if !maze.line_clear_margin(my_pos, muzzle, 0.5) {
                continue;
            }
            let mut p = muzzle;
            let mut v = angle_vec(ang).mul(phys.bullet_speed);
            let mut self_hit_tick = usize::MAX;
            let mut mate_hit_tick = usize::MAX;
            let mut best_hit: Option<(usize, f64, usize)> = None;
            for t in 1..=AIM_TICKS {
                let (np, nv) = advance_bullet(maze, p, v, wall_r);
                if t > 7 && self_obb.seg_hits(p, np, phys.bullet_r + 1.2) {
                    self_hit_tick = t;
                    break;
                }
                let mut stop = false;
                for (ei, e) in enemies.iter().enumerate() {
                    if !e.alive {
                        continue;
                    }
                    let target = preds[ei][t - 1];
                    // Conservative circle: only claim confident hits.
                    if dist_point_seg(target, p, np) < phys.chassis_w - 0.3 {
                        if best_hit.map(|(_, _, bt)| t < bt).unwrap_or(true) {
                            let d = np.dist(target);
                            best_hit = Some((ei, d, t));
                        }
                        stop = true;
                    }
                }
                for m in mates {
                    let mo = phys.hit_obb(V2::new(m.x, m.y), m.angle);
                    if mo.seg_hits(p, np, phys.bullet_r + 0.5) {
                        mate_hit_tick = t;
                        stop = true;
                    }
                }
                if stop || best_hit.is_some() {
                    p = np;
                    break;
                }
                p = np;
                v = nv;
            }
            let diff = angle_diff(my_angle, ang).abs();
            if let Some((ei, d, t)) = best_hit {
                if mate_hit_tick != usize::MAX {
                    continue;
                }
                if self_hit_tick != usize::MAX {
                    // Any predicted return to our own hull is dangerous: skip.
                    continue;
                }
                let bearing_err = angle_diff(ang, direct_ang).abs();
                let mut score = 420.0 - t as f64 * 2.4 + (5.0 - d).max(0.0) * 4.0;
                score -= bearing_err * 2.8;
                if ei != 0 {
                    score -= 45.0;
                }
                score -= diff * 0.8;
                if bearing_err < 6.0 {
                    score += 40.0;
                }
                let fireable = diff < 3.5 && t <= 32 && score > 60.0;
                shots.push(CombatShot {
                    angle: ang,
                    score,
                    hit_tick: t,
                    aligned: diff < 5.2,
                    current_hit: fireable,
                    current_tick: t,
                });
            }
        }
        let ep_dir = ep.sub(my_pos).angle();
        let mut best: Option<CombatShot> = None;
        let mut best_any: Option<CombatShot> = None;
        for s in &shots {
            if best.map(|b| s.score > b.score).unwrap_or(true) {
                best = Some(*s);
            }
            if s.current_hit {
                if best_any.map(|b| s.score > b.score).unwrap_or(true) {
                    best_any = Some(*s);
                }
            }
        }
        if let Some(mut b) = best {
            match best_any {
                Some(c) => {
                    b.current_hit = true;
                    b.current_tick = c.current_tick;
                }
                None => {
                    b.current_hit = false;
                    b.current_tick = 0;
                }
            }
            return Some(b);
        }
        // No geometric hit: face the enemy.
        let ang = (ep_dir / 10.0).round() * 10.0 % 360.0;
        Some(CombatShot {
            angle: ang,
            score: 5.0,
            hit_tick: 0,
            aligned: angle_diff(my_angle, ang).abs() < 5.2,
            current_hit: false,
            current_tick: 0,
        })
    }

    // ======================= movement ========================================
    #[allow(clippy::too_many_arguments)]
    fn tactical_move(
        &self,
        obs: &TickObservation,
        phys: &Phys,
        maze: &Maze,
        my_pos: V2,
        my_angle: f64,
        nav_heading: f64,
        goal: V2,
        combat: Option<&CombatShot>,
        enemies: &[TankObs],
        caution: bool,
    ) -> (i8, i8) {
        let me = &obs.me;
        let e = &enemies[0];
        let ep = V2::new(e.x, e.y);
        let dist_e = my_pos.dist(ep);
        let bearing = ep.sub(my_pos).angle();
        let los = maze.line_clear_margin(my_pos, ep, phys.bullet_r + 1.0);
        let mut desired = nav_heading;
        let mut throttle_plan = 0i8;
        if los && dist_e < 6.0 * maze.scale {
            // Duel stance: face the enemy, control range.
            let direct = (bearing / 10.0).round() * 10.0 % 360.0;
            desired = direct;
            if let Some(c) = combat {
                if c.hit_tick > 0 {
                    let err = angle_diff(c.angle, direct).abs();
                    if err < 13.0 {
                        desired = c.angle;
                    }
                }
            }
            let preferred = match me.weapon.as_str() {
                "gatling" | "frag" => 1.4 * maze.scale,
                "laser" | "death_ray" => 2.2 * maze.scale,
                "homing" | "remote" => 2.6 * maze.scale,
                _ => 1.15 * maze.scale,
            };
            if self.params.charge {
                throttle_plan = if dist_e > 0.55 * maze.scale { 1 } else { -1 };
            } else if dist_e > preferred + 0.5 * maze.scale {
                throttle_plan = 1;
            } else if dist_e < 0.55 * maze.scale {
                throttle_plan = -1;
            } else {
                throttle_plan = 0;
            }
            // If the direct line is blocked by a wall immediately ahead, move.
            if tank_hits_walls(
                maze,
                phys,
                my_pos.add(angle_vec(desired).mul(phys.move_fwd + 1.0)),
                desired,
                &mut Vec::new(),
            ) {
                throttle_plan = 0;
            }
        } else {
            desired = nav_heading;
            throttle_plan = if my_pos.dist(goal) > 3.0 { 1 } else { 0 };
        }
        // Stuck recovery: rotate toward an open neighbouring direction.
        if self.stuck > 10 || (caution && self.stuck > 5) {
            let (cx, cy) = maze.cell_of(my_pos);
            let mask = maze.open[cy * maze.w + cx];
            let mut best = desired;
            let mut bestd = f64::INFINITY;
            for (bit, ang) in [(1u8, 0.0), (2, 90.0), (4, 180.0), (8, 270.0)] {
                if mask & bit != 0 {
                    let d = angle_diff(my_angle, ang).abs();
                    if d < bestd {
                        bestd = d;
                        best = ang;
                    }
                }
            }
            if los {
                // Keep facing the enemy but slide along open directions if trapped.
                desired = if angle_diff(best, bearing).abs() < 70.0 { best } else { desired };
            } else {
                desired = best;
            }
        }
        let diff = angle_diff(my_angle, desired);
        let mut turn: i8 = 0;
        if diff > 3.5 {
            turn = 1;
        } else if diff < -3.5 {
            turn = -1;
        }
        let mut throttle: i8 = 0;
        if diff.abs() < 60.0 {
            throttle = throttle_plan;
        } else if diff.abs() > 140.0 {
            throttle = -throttle_plan.min(1);
        }
        // Do not drive into walls.
        let na = normalize_deg(my_angle + turn as f64 * 10.0);
        let ahead = my_pos.add(angle_vec(na).mul(phys.move_fwd + 2.0));
        if throttle > 0 && tank_hits_walls(maze, phys, ahead, na, &mut Vec::new()) {
            throttle = 0;
            if self.stuck > 4 {
                throttle = -1;
            }
        }
        // If we need to turn around a lot, prioritise turning over moving.
        if diff.abs() > 55.0 {
            throttle = 0;
        }
        let _ = me;
        (turn, throttle)
    }

    #[allow(clippy::too_many_arguments)]
    fn dodge_beam(
        &self,
        phys: &Phys,
        maze: &Maze,
        my_pos: V2,
        my_angle: f64,
        threats: &[Threat],
        goal: V2,
        nav_heading: f64,
        combat_angle: f64,
    ) -> (i8, i8) {
        #[derive(Clone)]
        struct Node {
            pos: V2,
            angle: f64,
            first: (i8, i8),
            score: f64,
            alive: bool,
        }
        let depth = self.params.beam_depth;
        let width = self.params.beam_width;
        let tank_r = (phys.chassis_l * phys.chassis_l + phys.chassis_w * phys.chassis_w).sqrt()
            + phys.bullet_r
            + 0.6;
        let mut beam: Vec<Node> = vec![Node {
            pos: my_pos,
            angle: my_angle,
            first: (0, 0),
            score: 0.0,
            alive: true,
        }];
        let mut root_alive = 0usize;
        for d in 0..depth {
            let mut next: Vec<Node> = Vec::with_capacity(width * 9);
            for node in &beam {
                if !node.alive {
                    continue;
                }
                for turn in [-1i8, 0, 1] {
                    for throttle in [-1i8, 0, 1] {
                        let expected = if throttle > 0 {
                            phys.tank_speed
                        } else if throttle < 0 {
                            phys.tank_back_speed
                        } else {
                            0.0
                        };
                        let (np, na) = step_tank(maze, phys, node.pos, node.angle, turn, throttle);
                        let moved = np.dist(node.pos);
                        let mut score = node.score;
                        if expected > 1.0 && moved < expected * 0.35 {
                            score -= 1.2;
                        }
                        if !maze.in_bounds(np, phys.move_side * 0.8) {
                            score -= 4.0;
                        }
                        let clearance = maze.wall_clearance(np);
                        if clearance < phys.move_side + 5.0 {
                            score -= (phys.move_side + 5.0 - clearance) * 1.8;
                        }
                        let mut dead = false;
                        for th in threats {
                            if let Some((a, b)) = th.path.get(d) {
                                let dd = seg_seg_dist(node.pos, np, *a, *b);
                                if dd < tank_r {
                                    dead = true;
                                    score -= 100000.0;
                                } else if dd < tank_r + 8.0 {
                                    score -= (tank_r + 8.0 - dd) * 2.2;
                                }
                            }
                        }
                        if dead {
                            continue;
                        }
                        let before = node.pos.dist(goal);
                        let after = np.dist(goal);
                        score += (before - after) * self.params.progress_w;
                        if moved > 1.0 {
                            score += 0.55;
                        } else {
                            score -= 0.35;
                        }
                        score -= angle_diff(na, combat_angle).abs() * 0.025;
                        let first = if d == 0 { (turn, throttle) } else { node.first };
                        if d == 0 {
                            root_alive += 1;
                        }
                        next.push(Node {
                            pos: np,
                            angle: na,
                            first,
                            score,
                            alive: true,
                        });
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            next.sort_by(|a, b| b.score.total_cmp(&a.score));
            next.truncate(width);
            beam = next;
        }
        beam.sort_by(|a, b| b.score.total_cmp(&a.score));
        if root_alive > 0 {
            if let Some(n) = beam.first() {
                return n.first;
            }
        }
        // Last resort: every action looks fatal. Choose the one that maximises
        // the minimum future clearance (delays / may slip past).
        let _ = (nav_heading,);
        self.desperate_dodge(phys, maze, my_pos, my_angle, threats, tank_r)
    }

    fn desperate_dodge(
        &self,
        phys: &Phys,
        maze: &Maze,
        my_pos: V2,
        my_angle: f64,
        threats: &[Threat],
        tank_r: f64,
    ) -> (i8, i8) {
        let mut best_action = (0i8, 0i8);
        let mut best_score = f64::NEG_INFINITY;
        for turn in [-1i8, 0, 1] {
            for throttle in [-1i8, 0, 1] {
                let (mut p, mut a) = step_tank(maze, phys, my_pos, my_angle, turn, throttle);
                let mut score = 0.0;
                let mut local_best = f64::INFINITY;
                for d in 0..14usize {
                    let mut minclear = f64::INFINITY;
                    for th in threats {
                        if let Some((u, v)) = th.path.get(d) {
                            let dd = dist_point_seg(p, *u, *v) - tank_r;
                            minclear = minclear.min(dd);
                        }
                    }
                    if minclear.is_finite() {
                        local_best = local_best.min(minclear);
                        score += minclear.min(0.0) * 10.0 + minclear.max(0.0).min(8.0) * 0.5;
                    }
                    // greedy: move toward the safest neighbour
                    let mut bestn = (p, a, f64::NEG_INFINITY);
                    for t2 in [-1i8, 0, 1] {
                        for th2 in [-1i8, 0, 1] {
                            let (np, na) = step_tank(maze, phys, p, a, t2, th2);
                            let mut mc = f64::INFINITY;
                            for th in threats {
                                if let Some((u, v)) = th.path.get(d + 1) {
                                    mc = mc.min(dist_point_seg(np, *u, *v) - tank_r);
                                }
                            }
                            if mc > bestn.2 {
                                bestn = (np, na, mc);
                            }
                        }
                    }
                    if bestn.2 > f64::NEG_INFINITY {
                        p = bestn.0;
                        a = bestn.1;
                    }
                }
                score += local_best.max(-40.0) * 3.0;
                if score > best_score {
                    best_score = score;
                    best_action = (turn, throttle);
                }
            }
        }
        best_action
    }

    /// Would a straight shot along `my_angle` avoid hitting ourselves before reaching an enemy?
    fn direct_shot_safe(
        &self,
        phys: &Phys,
        maze: &Maze,
        my_pos: V2,
        my_angle: f64,
        enemies: &[TankObs],
    ) -> bool {
        let wall_r = phys.bullet_wall_r(maze);
        let self_obb = phys.hit_obb(my_pos, my_angle);
        let mut p = phys.muzzle_pos(my_pos, my_angle);
        let mut v = angle_vec(my_angle).mul(phys.bullet_speed);
        for t in 1..=220usize {
            let (np, nv) = advance_bullet(maze, p, v, wall_r);
            if t > 6 && self_obb.seg_hits(p, np, phys.bullet_r + 0.8) {
                return false;
            }
            for e in enemies {
                if e.alive && !self.params.self_strict {
                    let eo = phys.hit_obb(V2::new(e.x, e.y), e.angle);
                    if eo.seg_hits(p, np, phys.bullet_r + 0.6) {
                        return true;
                    }
                }
            }
            p = np;
            v = nv;
        }
        true
    }

    // ======================= weapons =========================================
    #[allow(clippy::too_many_arguments)]
    fn weapon_action(
        &self,
        obs: &TickObservation,
        phys: &Phys,
        maze: &Maze,
        my_pos: V2,
        my_angle: f64,
        enemies: &[TankObs],
        mates: &[TankObs],
        combat: Option<&CombatShot>,
        threats: &[Threat],
        imminent: bool,
    ) -> (bool, &'static str) {
        let me = &obs.me;
        if me.control_locked {
            // RC missile steering handled below.
            if let Some(rc) = &me.my_rc_missile {
                return (false, "RC");
            }
            return (false, "locked");
        }
        let e0 = &enemies[0];
        let ep = V2::new(e0.x, e0.y);
        let dist = my_pos.dist(ep);
        let los = maze.line_clear_margin(my_pos, ep, phys.bullet_r + 0.5);
        match me.weapon.as_str() {
            "bullet" => {
                let bearing = ep.sub(my_pos).angle();
                let err = angle_diff(my_angle, bearing).abs();
                let muzzle = phys.muzzle_pos(my_pos, my_angle);
                let muzzle_clear = maze.line_clear_margin(my_pos, muzzle, 0.6);
                let safe = self.direct_shot_safe(phys, maze, my_pos, my_angle, enemies);
                let ok = los
                    && muzzle_clear
                    && err < self.params.fire_angle
                    && dist < self.params.fire_range * maze.scale
                    && me.live_bullets < self.params.max_live.min(me.max_bullets)
                    && safe;
                if ok && me.live_bullets < me.max_bullets {
                    (true, "shoot")
                } else {
                    (false, "aim")
                }
            }
            "laser" => {
                let hit = combat.map(|c| c.score > 500.0).unwrap_or(false);
                (hit && !imminent, "laser")
            }
            "frag" => {
                if let Some(frag) = &me.my_frag {
                    if frag.can_detonate {
                        let fp = V2::new(frag.x, frag.y);
                        let de = fp.dist(ep);
                        let dm = fp.dist(my_pos);
                        let clear = maze.line_clear_margin(fp, ep, 2.0);
                        let self_clear =
                            dm > 1.8 * maze.scale || !maze.line_clear_margin(fp, my_pos, 1.0);
                        if de < 1.55 * maze.scale && self_clear && clear {
                            return (true, "detonate");
                        }
                    }
                    (false, "frag-fly")
                } else {
                    let aligned = combat.map(|c| c.aligned).unwrap_or(false);
                    let good = aligned && dist < 8.0 * maze.scale && los;
                    (good && !imminent, "frag")
                }
            }
            "gatling" => {
                let spinning = me.gatling.active || me.gatling.spinning;
                if spinning {
                    (true, "gatling")
                } else {
                    let aligned = combat.map(|c| c.aligned).unwrap_or(false);
                    let good = aligned && dist < 7.0 * maze.scale;
                    (good && !imminent, "spinup")
                }
            }
            "homing" => {
                let aligned = combat.map(|c| c.aligned).unwrap_or(false);
                if aligned && dist > 1.2 * maze.scale && !imminent {
                    (true, "homing")
                } else {
                    (false, "homing-aim")
                }
            }
            "remote" => {
                if me.my_rc_missile.is_some() {
                    // steering is separate; never cancel unless very threatened
                    (false, "steer")
                } else {
                    let aligned = combat.map(|c| c.aligned).unwrap_or(false);
                    let clear = maze.line_clear_margin(
                        my_pos,
                        phys.muzzle_pos(my_pos, my_angle),
                        1.0,
                    );
                    (aligned && clear && !imminent, "rc-fire")
                }
            }
            "death_ray" => {
                let dir = ep.sub(my_pos).angle();
                let err = angle_diff(my_angle, dir).abs();
                let safe = !imminent || dist < 3.0 * maze.scale;
                (err < 5.5 && safe, "deathray")
            }
            "mine" => {
                let memthreat = threats
                    .iter()
                    .filter(|t| t.owner != me.id)
                    .any(|t| t.min_clearance(my_pos, 0.0).1 < 14);
                let close_enemy = dist < 4.0 * maze.scale;
                let want = (close_enemy || memthreat) && me.mines_left > 0 && !imminent;
                (want, "mine")
            }
            _ => {
                let aligned = combat.map(|c| c.aligned).unwrap_or(false);
                (aligned && !imminent, "fire")
            }
        }
    }
}

fn wp_angle(from: V2, to: V2) -> f64 {
    let d = to.sub(from);
    if d.len() < 1e-6 {
        0.0
    } else {
        d.angle()
    }
}

pub fn angle_dist_norm(a: f64, b: f64) -> f64 {
    angle_diff(a, b).abs()
}
