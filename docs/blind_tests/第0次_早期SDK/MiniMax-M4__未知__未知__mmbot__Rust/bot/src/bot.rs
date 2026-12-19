//! Decision engine: threat prediction, beam-search motion planning, weapon handling.

use crate::geom::{angle_diff, angle_vec, dist_point_segment, norm_angle, vec_to_angle};
use crate::protocol::*;
use crate::sim::*;
use crate::world::World;
use std::collections::HashMap;

const HORIZON: usize = 36;
const MACRO_TICKS: usize = 3;
const DEPTH: usize = HORIZON / MACRO_TICKS;
const SHOT_SIM_TICKS: usize = 250;
/// A returning round only has to be ruled out over the horizon the planner can
/// still react to; past that the round is a live threat in `obs.bullets`.
const SELF_CHECK_TICKS: usize = 60;
const THREAT_SIM_TICKS: usize = 70;

const MACROS: [Keys; 9] = [
    Keys { forward: false, backward: false, left: false, right: false },
    Keys { forward: true, backward: false, left: false, right: false },
    Keys { forward: false, backward: true, left: false, right: false },
    Keys { forward: false, backward: false, left: true, right: false },
    Keys { forward: false, backward: false, left: false, right: true },
    Keys { forward: true, backward: false, left: true, right: false },
    Keys { forward: true, backward: false, left: false, right: true },
    Keys { forward: false, backward: true, left: true, right: false },
    Keys { forward: false, backward: true, left: false, right: true },
];

#[derive(Clone)]
struct Threat {
    pts: Vec<(f64, f64)>,
    inflate: f64,
    owner: usize,
}

struct LineDanger {
    pts: Vec<[f64; 2]>,
    t0: usize,
    t1: usize,
    hard: bool,
}

struct Shot {
    angle: f64,
    hit_tick: usize,
    enemy: usize,
    self_tick: usize,
    near: f64,
}

#[derive(Clone, Copy)]
struct PlanResult {
    first: usize,
    score: f64,
    died: bool,
}

#[derive(Clone, Copy)]
struct Node {
    tank: Tank,
    score: f64,
    first: usize,
    dead: bool,
    contacts: u32,
    hits: u32,
}

pub struct Bot {
    world: Option<World>,
    world_key: (u64, u32, u32),
    prev_fire: bool,
    round: u64,
    enemy_prev: HashMap<usize, (f64, f64, f64)>,
    enemy_vel: HashMap<usize, (f64, f64)>,
    my_mines: Vec<(f64, f64)>,
    last_shot_tick: u64,
    pub dbg_base: String,
    pub dbg_fire: String,
    pub frag_mode: bool,
    pub dbg_stay: usize,
    last_mine_tick: u64,
    gatling_wanted: bool,
}

impl Bot {
    pub fn new() -> Self {
        Bot {
            world: None,
            world_key: (u64::MAX, 0, 0),
            prev_fire: false,
            round: u64::MAX,
            enemy_prev: HashMap::new(),
            enemy_vel: HashMap::new(),
            my_mines: Vec::new(),
            last_shot_tick: 0,
            dbg_base: String::new(),
            dbg_fire: String::new(),
            frag_mode: false,
            dbg_stay: 0,
            last_mine_tick: 0,
            gatling_wanted: false,
        }
    }

    fn sync_world(&mut self, obs: &TickObservation) {
        let key = (obs.round, obs.maze.width, obs.maze.height);
        if self.world.is_none() || self.world_key != key {
            self.world = Some(World::new(&obs.maze));
            self.world_key = key;
        }
        if self.round != obs.round {
            self.round = obs.round;
            self.my_mines.clear();
            self.enemy_prev.clear();
            self.enemy_vel.clear();
            self.gatling_wanted = false;
            // ticks restart at 0 each round, so a stale timestamp would keep the
            // fire gate shut for the whole round
            self.last_shot_tick = 0;
            self.last_mine_tick = 0;
            self.prev_fire = false;
        }
    }

    pub fn decide(&mut self, obs: &TickObservation) -> BotAction {
        // The engine keeps simulating (and scoring) during `aftermath`, so stray
        // bullets can still turn a won round into a draw: keep dodging.
        if !obs.me.alive || (obs.phase != "playing" && obs.phase != "aftermath") {
            self.prev_fire = false;
            return BotAction::default();
        }
        self.sync_world(obs);
        let world = self.world.take().unwrap();
        let act = self.decide_with(obs, &world);
        self.world = Some(world);
        return act;
    }

    fn decide_with(&mut self, obs: &TickObservation, world: &World) -> BotAction {
        let scale = world.scale;
        let unit = scale / 50.0;
        let ts = obs.me.tank_scale;
        let me = Tank { x: obs.me.x, y: obs.me.y, a: obs.me.angle };
        let wall_r = 55.0 * ts;
        self.frag_mode = obs.me.weapon == "frag";

        // ---- enemy bookkeeping -------------------------------------------------
        let is_enemy = |t: &TankObs| t.alive && t.id != obs.me.id && (obs.me.team.is_none() || t.team != obs.me.team);
        let mut enemies: Vec<&TankObs> = obs.tanks.iter().filter(|t| is_enemy(t)).collect();
        // A round that clips a teammate costs us the round just as surely as one
        // that comes back at us.
        let friends: Vec<Tank> = obs
            .tanks
            .iter()
            .filter(|t| t.alive && t.id != obs.me.id && !is_enemy(t))
            .map(|t| Tank { x: t.x, y: t.y, a: t.angle })
            .collect();
        enemies.sort_by(|a, b| {
            (a.x - me.x).hypot(a.y - me.y).total_cmp(&(b.x - me.x).hypot(b.y - me.y))
        });
        for t in &enemies {
            if let Some(p) = self.enemy_prev.get(&t.id) {
                self.enemy_vel.insert(t.id, (t.x - p.0, t.y - p.1));
            }
            self.enemy_prev.insert(t.id, (t.x, t.y, t.angle));
        }

        // ---- own mine memory ---------------------------------------------------
        for m in &obs.mines {
            if m.owner == obs.me.id {
                let known = self.my_mines.iter().any(|p| (p.0 - m.x).hypot(p.1 - m.y) < 4.0);
                if !known {
                    self.my_mines.push((m.x, m.y));
                }
            }
        }

        // ---- RC missile: steer it, nothing else --------------------------------
        if let Some(rc) = &obs.me.my_rc_missile {
            let act = self.steer_rc(obs, world, rc, &enemies);
            self.prev_fire = act.fire;
            return act;
        }

        // ---- threats -----------------------------------------------------------
        let threats = build_threats(obs, world, unit, &enemies);
        let lines = build_line_dangers(obs, world, unit);
        let static_dangers = build_static_dangers(obs, &self.my_mines, ts);

        let shield_left = match &obs.me.equipment {
            Some(TankEquipmentObs::Shield { impacts_left, .. }) => *impacts_left,
            _ => 0,
        };
        let danger_w = if shield_left > 0 { 0.35 } else { 1.0 };

        // ---- navigation goal ---------------------------------------------------
        let goal = self.pick_goal(obs, world, &enemies);

        // ---- shot search -------------------------------------------------------
        let paths = enemy_paths(world, unit, ts, &enemies, &self.enemy_prev);
        let shots = evaluate_shots(obs, world, unit, ts, &me, &enemies, &paths);
        let best_shot = pick_best_shot(&shots, me.a);
        let aim_angle = best_shot.map(|s| s.angle);

        // ---- motion plan -------------------------------------------------------
        let base = self.plan(
            world, unit, ts, wall_r, &me, &threats, &lines, &static_dangers, goal,
            aim_angle, danger_w, shield_left as u32, &enemies, None,
        );

        // ---- fire decision: the round leaves at our pose AFTER this tick's keys --
        let gap = obs.tick.saturating_sub(self.last_shot_tick);
        let min_gap = if obs.me.weapon == "frag" { 20 } else { 6 };
        let strict = obs.me.live_bullets >= 3;
        let mut best_fire: Option<(usize, Bullet, f64, Option<(f64, f64)>, usize)> = None;
        let mut why: &'static str = "gap";
        if gap >= min_gap && (obs.me.weapon == "bullet" || obs.me.weapon == "frag") {
            let bk = MACROS[base.first];
            let mut turns = [0i8, -1, 1];
            if bk.left {
                turns = [-1, 0, 1];
            } else if bk.right {
                turns = [1, 0, -1];
            }
            for &turn in &turns {
                let want = Keys {
                    forward: bk.forward,
                    backward: bk.backward,
                    left: turn < 0,
                    right: turn > 0,
                };
                let Some(mi) = MACROS.iter().position(|m| {
                    m.forward == want.forward && m.backward == want.backward
                        && m.left == want.left && m.right == want.right
                }) else { continue };
                // a frag keeps bouncing until we detonate it, so it needs a longer
                // look-back than a round that expires on its own
                let self_horizon = if obs.me.weapon == "frag" { 140 } else { SELF_CHECK_TICKS };
                if let Some((shot, b, burst)) = fire_option(
                    obs, world, unit, ts, &me, &enemies, &paths, want, strict, self_horizon,
                    &friends, &mut why,
                ) {
                    let q = if shot.hit_tick > 0 {
                        1000.0 - shot.hit_tick as f64
                    } else {
                        500.0 - shot.near
                    };
                    if best_fire.as_ref().map_or(true, |c| q > c.2) {
                        best_fire = Some((mi, b, q, burst, shot.hit_tick));
                    }
                    break;
                }
            }
        }

        self.dbg_base = format!("{}:{:.1}:{}", base.first, base.score, base.died as u8);
        self.dbg_fire = why.to_string();
        self.dbg_stay = stay_hit_tick(world, unit, ts, wall_r, &me, &threats);
        let mut allow_round = false;
        let first = if let Some((mi, b, _, burst, hit_tick)) = best_fire {
            let mut th2 = threats.clone();
            let mut sim = b;
            let mut pts = Vec::with_capacity(THREAT_SIM_TICKS);
            for _ in 0..THREAT_SIM_TICKS {
                bullet_step(&mut sim, world);
                pts.push((sim.x, sim.y));
            }
            th2.push(Threat { pts, inflate: 1.0, owner: obs.me.id });
            // The shrapnel cloud only matters while we could still be standing
            // in it; a burst past the planning horizon is covered by the escape
            // check that cleared the shot in the first place.
            let mut sd2 = static_dangers.clone();
            if obs.me.weapon == "frag" && hit_tick > 0 && hit_tick <= HORIZON {
                if let Some((bx, by)) = burst {
                    sd2.push((bx, by, FRAG_REACH * world.scale));
                }
            }
            let alt = self.plan(
                world, unit, ts, wall_r, &me, &th2, &lines, &sd2, goal,
                aim_angle, danger_w, shield_left as u32, &enemies, Some(mi),
            );
            if !alt.died && alt.score > base.score - 14.0 {
                allow_round = true;
                self.dbg_fire = format!("FIRE h={}", hit_tick);
                mi
            } else {
                self.dbg_fire =
                    format!("alt-died h={} {}/{}", hit_tick, alt.died as u8, alt.score);
                base.first
            }
        } else {
            base.first
        };
        let keys = MACROS[first];

        // ---- weapon layer ------------------------------------------------------
        let mut action = BotAction {
            forward: keys.forward,
            backward: keys.backward,
            left: keys.left,
            right: keys.right,
            fire: false,
            thought: None,
        };
        self.weapon_layer(
            obs, world, unit, ts, &me, &enemies, &shots, best_shot, &threats, allow_round,
            &mut action,
        );
        self.prev_fire = action.fire;
        action
    }

    fn pick_goal(
        &self,
        obs: &TickObservation,
        world: &World,
        enemies: &[&TankObs],
    ) -> Option<(f64, f64, bool)> {
        // (x, y, is_crate)
        let me = &obs.me;
        let crate_obs = obs
            .crates
            .iter()
            .filter(|c| c.landed)
            .min_by(|a, b| (a.x - me.x).hypot(a.y - me.y).total_cmp(&(b.x - me.x).hypot(b.y - me.y)));
        let Some(enemy) = enemies.first() else {
            return crate_obs.map(|c| (c.x, c.y, true));
        };
        let d_enemy = (enemy.x - me.x).hypot(enemy.y - me.y);
        if me.weapon == "bullet" {
            if let Some(c) = crate_obs {
                let d_crate = (c.x - me.x).hypot(c.y - me.y);
                let field = world.bfs_from(me.x, me.y);
                let pc = World::field_at(&field, world.width, c.x, c.y, world.scale, world.height);
                let pe = World::field_at(&field, world.width, enemy.x, enemy.y, world.scale, world.height);
                let (pc, pe) = (if pc < 0 { 30 } else { pc }, if pe < 0 { 30 } else { pe });
                if d_crate < 1.2 * world.scale
                    || (pc as f64) <= (pe as f64) + 2.0
                    || d_crate < d_enemy * 0.9
                {
                    return Some((c.x, c.y, true));
                }
            }
        }
        Some((enemy.x, enemy.y, false))
    }

    // ------------------------------------------------------------------ plan
    #[allow(clippy::too_many_arguments)]
    fn plan(
        &self,
        world: &World,
        unit: f64,
        ts: f64,
        wall_r: f64,
        me: &Tank,
        threats: &[Threat],
        lines: &[LineDanger],
        statics: &[(f64, f64, f64)],
        goal: Option<(f64, f64, bool)>,
        aim_angle: Option<f64>,
        danger_w: f64,
        absorb: u32,
        enemies: &[&TankObs],
        force_first: Option<usize>,
    ) -> PlanResult {
        let beam = if threats.len() > 14 { 14 } else { 26 };
        let mut level: Vec<Node> = vec![Node {
            tank: *me,
            score: 0.0,
            first: 0,
            dead: false,
            contacts: 0,
            hits: 0,
        }];

        // BFS field from the goal so plans follow corridors instead of hugging walls.
        let mut goal_field: Option<Vec<i32>> = None;
        if let Some((gx, gy, _)) = goal {
            goal_field = Some(world.bfs_from(gx, gy));
        }

        let pref = 1.25 * world.scale;

        for depth in 0..DEPTH {
            let mut next: Vec<Node> = Vec::with_capacity(beam * 9);
            let mut seen: HashMap<u64, usize> = HashMap::new();
            let t0 = depth * MACRO_TICKS;
            for node in &level {
                if node.dead {
                    next.push(*node);
                    continue;
                }
                for mi in 0..MACROS.len() {
                    if depth == 0 {
                        if let Some(f) = force_first {
                            if mi != f {
                                continue;
                            }
                        }
                    }
                    let mut t = node.tank;
                    let mut dead = false;
                    let mut death_tick = 0usize;
                    let mut contacts = node.contacts;
                    let mut hits = node.hits;
                    let mut prox = 0.0f64;
                    for step in 0..MACRO_TICKS {
                        let tick = t0 + step + 1;
                        if t.step(MACROS[mi], world, unit, wall_r) {
                            contacts += 1;
                        }
                        if !dead {
                            // A shield soaks up a hit, so a plan that takes one is
                            // only dead once it runs out of impacts to spend.
                            let mut hit = false;
                            if let Some(k) = tick_danger(tick, &t, ts, threats) {
                                if k > 0.0 {
                                    hit = true;
                                } else {
                                    prox += -k;
                                }
                            }
                            for ld in lines {
                                if tick >= ld.t0 && tick <= ld.t1 {
                                    let d = polyline_dist(&t, ld);
                                    if d < 0.0 {
                                        hit = true;
                                    } else {
                                        // d is the margin past the lethal band, so
                                        // the cost has to fall off with it
                                        prox += (1.0 - d).clamp(0.0, 1.0);
                                    }
                                }
                            }
                            if hit {
                                hits += 1;
                                if hits > absorb {
                                    dead = true;
                                    death_tick = tick;
                                }
                            }
                        }
                        if dead {
                            break;
                        }
                    }
                    let first = if depth == 0 { mi } else { node.first };
                    if dead {
                        // Unavoidable: keep the option, ranked by how late it dies.
                        let s = node.score - 5000.0 + death_tick as f64 * 50.0;
                        next.push(Node { tank: t, score: s, first, dead: true, contacts, hits });
                        continue;
                    }
                    let mut s = node.score;
                    s -= 2.2 * (contacts.min(8) as f64);
                    s -= 0.9 * danger_w * prox;
                    // spending a shield impact is a real cost, just not a fatal one
                    s -= 30.0 * hits as f64;

                    // static dangers (mines)
                    for &(sx, sy, sr) in statics {
                        let d = (t.x - sx).hypot(t.y - sy) - sr;
                        if d < 0.0 {
                            s -= 400.0;
                        } else if d < 12.0 {
                            s -= (12.0 - d) * 1.5;
                        }
                    }

                    // goal shaping
                    if let (Some((gx, gy, _)), Some(field)) = (goal, &goal_field) {
                        let cd = World::field_at(field, world.width, t.x, t.y, world.scale, world.height);
                        let cdv = if cd < 0 { 30 } else { cd };
                        s -= 2.4 * cdv as f64;
                        let d = (t.x - gx).hypot(t.y - gy);
                        s -= 0.02 * (d - pref).abs();
                    }

                    // dead ends and wall-hugging spots are where a full salvo ends us
                    let (ccx, ccy) = world.cell_of(t.x, t.y);
                    let edges = world.open_edges(ccx, ccy);
                    s -= (4 - edges) as f64 * 1.6;
                    let clr = world.clearance(t.x, t.y, 0.0);
                    let want = 0.45 * world.scale;
                    if clr < want {
                        s -= (want - clr) * 0.06;
                    }

                    // line of sight to the nearest enemy is worth having
                    if let Some(e) = enemies.first() {
                        let see = world.clear_los(t.x, t.y, e.x, e.y);
                        if see {
                            s += 5.0;
                        }
                        let d = (t.x - e.x).hypot(t.y - e.y);
                        if d < 0.8 * world.scale {
                            s -= (0.8 * world.scale - d) * 0.25;
                        }
                        // a frag bursts on contact, so it can only be fired from
                        // outside its own shrapnel reach
                        if self.frag_mode && see {
                            let reach = FRAG_REACH * world.scale;
                            if d < reach {
                                s -= (reach - d) * 0.6;
                            }
                        }
                    }

                    // prefer facing the shot
                    if let Some(a) = aim_angle {
                        let d = angle_diff(t.a, a).abs();
                        s += 6.0 * (1.0 - d / 180.0);
                    }

                    let key = (((t.x / 5.0) as i64) as u64 & 0xFFFF) << 40
                        | (((t.y / 5.0) as i64) as u64 & 0xFFFF) << 24
                        | (((t.a / 10.0) as i64) as u64 & 0xFFF) << 12
                        | ((depth as u64) & 0xFFF);
                    match seen.get(&key) {
                        Some(&idx) => {
                            if s > next[idx].score {
                                next[idx] =
                                    Node { tank: t, score: s, first, dead: false, contacts, hits };
                            }
                        }
                        None => {
                            seen.insert(key, next.len());
                            next.push(Node { tank: t, score: s, first, dead: false, contacts, hits });
                        }
                    }
                }
            }
            if next.is_empty() {
                return PlanResult { first: 0, score: -1.0e6, died: true };
            }
            next.sort_by(|a, b| b.score.total_cmp(&a.score));
            next.truncate(beam);
            level = next;
        }

        // Final safety pass: don't stop somewhere a bullet will sweep later.
        let mut best = 0usize;
        let mut best_s = f64::NEG_INFINITY;
        for (i, n) in level.iter().enumerate() {
            let mut s = n.score;
            for tick in (HORIZON + 1)..=THREAT_SIM_TICKS {
                if let Some(k) = tick_danger(tick, &n.tank, ts, threats) {
                    if k > 0.0 {
                        s -= 60.0;
                    } else {
                        s += 3.0 * k;
                    }
                }
            }
            if s > best_s {
                best_s = s;
                best = i;
            }
        }
        PlanResult { first: level[best].first, score: best_s, died: level[best].dead }
    }

    // ------------------------------------------------------------------ RC
    fn steer_rc(
        &mut self,
        obs: &TickObservation,
        world: &World,
        rc: &MyRcMissileObs,
        enemies: &[&TankObs],
    ) -> BotAction {
        let Some(e) = enemies.first() else {
            return BotAction { thought: Some("RC idle".into()), ..Default::default() };
        };
        // cancel if the missile is looping back at us or we are under fire
        let d_me = (rc.x - obs.me.x).hypot(rc.y - obs.me.y);
        let closing = (rc.vx * (obs.me.x - rc.x) + rc.vy * (obs.me.y - rc.y)) > 0.0;
        let mut cancel = d_me < 1.1 * world.scale && closing;
        for b in &obs.bullets {
            let d = (b.x - obs.me.x).hypot(b.y - obs.me.y);
            if d < 2.2 * world.scale {
                let toward = b.vx * (obs.me.x - b.x) + b.vy * (obs.me.y - b.y) > 0.0;
                if toward {
                    cancel = true;
                }
            }
        }
        if cancel {
            let fire = !self.prev_fire;
            return BotAction { fire, thought: Some("RC cancel".into()), ..Default::default() };
        }
        let (wx, wy) = world.next_waypoint(rc.x, rc.y, e.x, e.y);
        let diff = angle_diff(rc.angle, vec_to_angle(wx - rc.x, wy - rc.y));
        BotAction {
            left: diff < -4.0,
            right: diff > 4.0,
            thought: Some("RC steer".into()),
            ..Default::default()
        }
    }

    // ------------------------------------------------------------------ weapons
    #[allow(clippy::too_many_arguments)]
    fn weapon_layer(
        &mut self,
        obs: &TickObservation,
        world: &World,
        unit: f64,
        ts: f64,
        me: &Tank,
        enemies: &[&TankObs],
        shots: &[Shot],
        best_shot: Option<&Shot>,
        threats: &[Threat],
        allow_round: bool,
        action: &mut BotAction,
    ) {
        let scale = world.scale;
        let weapon = obs.me.weapon.as_str();
        let Some(enemy) = enemies.first() else {
            action.thought = Some("idle".into());
            return;
        };
        let d_enemy = (enemy.x - me.x).hypot(enemy.y - me.y);
        let enemy_ang = vec_to_angle(enemy.x - me.x, enemy.y - me.y);
        let diff = angle_diff(me.a, enemy_ang);
        let los = world.clear_los(me.x, me.y, enemy.x, enemy.y);
        let locked = obs.me.control_locked;

        // -- frag mid-air detonation has priority over everything else
        if let Some(frag) = &obs.me.my_frag {
            if frag.can_detonate {
                let d_e = (frag.x - enemy.x).hypot(frag.y - enemy.y);
                let d_m = (frag.x - me.x).hypot(frag.y - me.y);
                // 40 fragments fly outward from the burst point: either be well
                // clear of it or have a wall between us and the blast.
                let safe = d_m > 2.3 * scale || !world.clear_los(frag.x, frag.y, me.x, me.y);
                if d_e < 1.4 * scale && safe
                    && world.clear_los(frag.x, frag.y, enemy.x, enemy.y)
                {
                    action.fire = !self.prev_fire;
                    action.thought = Some("frag detonate".into());
                    return;
                }
            }
        }

        // -- gatling: once started, never let go until empty
        if weapon == "gatling" {
            let g = &obs.me.gatling;
            if g.active || g.spinning || self.gatling_wanted {
                if g.shots_left == 0 && !g.active && !g.spinning {
                    self.gatling_wanted = false;
                } else {
                    let own_risk = threats
                        .iter()
                        .any(|t| t.owner == obs.me.id && own_round_soon(t, me, ts, 8));
                    if own_risk {
                        action.fire = false;
                        self.gatling_wanted = false;
                        action.thought = Some("gatling abort".into());
                        return;
                    }
                    action.fire = true;
                    self.gatling_wanted = true;
                    action.left = diff < -4.0;
                    action.right = diff > 4.0;
                    action.forward = false;
                    action.backward = false;
                    action.thought = Some("gatling hold".into());
                    return;
                }
            }
        }

        if locked {
            action.forward = false;
            action.backward = false;
            action.left = false;
            action.right = false;
            action.thought = Some("locked".into());
            return;
        }

        let pulse = |want: bool, prev: bool| want && !prev;

        match weapon {
            "laser" => {
                let mut hit = false;
                if let Some(pts) = &obs.me.my_aimer {
                    let rad = 42.0 * ts;
                    'outer: for seg in pts.windows(2) {
                        for e in enemies {
                            if dist_point_segment(e.x, e.y, seg[0][0], seg[0][1], seg[1][0], seg[1][1]) < rad {
                                hit = true;
                                break 'outer;
                            }
                        }
                    }
                    // self-hit check on reflected segments
                    if hit && pts.len() > 2 {
                        for seg in pts.windows(2).skip(1) {
                            if dist_point_segment(me.x, me.y, seg[0][0], seg[0][1], seg[1][0], seg[1][1])
                                < 45.0 * ts
                            {
                                hit = false;
                            }
                        }
                    }
                }
                if hit {
                    action.fire = pulse(true, self.prev_fire);
                    action.thought = Some("laser".into());
                } else {
                    let len = 200.0 * unit;
                    let mut best_turn = 0i8;
                    let mut best_d = f64::INFINITY;
                    for turn in [-1i8, 1, 0] {
                        let a = norm_angle(me.a + turn as f64 * 10.0);
                        let pts = laser_trace(world, me.x, me.y, a, len);
                        let mut d = path_dist_to(&pts, enemy.x, enemy.y);
                        if path_dist_to(&pts, me.x, me.y) < 45.0 * ts {
                            d += 500.0;
                        }
                        if d < best_d {
                            best_d = d;
                            best_turn = turn;
                        }
                    }
                    action.left = best_turn < 0;
                    action.right = best_turn > 0;
                    action.thought = Some("laser aim".into());
                }
            }
            "death_ray" => {
                action.forward = false;
                action.backward = false;
                action.left = diff < -3.0;
                action.right = diff > 3.0;
                if diff.abs() < 6.0 && !incoming_soon(threats, me, ts, 16) {
                    action.fire = pulse(true, self.prev_fire);
                    action.thought = Some("death ray".into());
                } else {
                    action.thought = Some("death ray aim".into());
                }
            }
            "el_toro" => {
                if let Some(TankEquipmentObs::ElToro { phase, .. }) = &obs.me.equipment {
                    if phase != "idle" && phase != "ready" {
                        action.forward = false;
                        action.backward = false;
                        action.left = false;
                        action.right = false;
                        action.thought = Some("toro charge".into());
                        return;
                    }
                }
                let clear_ahead = corridor_clear(world, me, 2.4 * scale, ts);
                let flanked = threats.iter().any(|t| {
                    t.owner != obs.me.id
                        && own_round_soon(t, me, ts, 14)
                        && !frontal_threat(t, me, 35.0)
                });
                if los && diff.abs() < 12.0 && d_enemy < 2.8 * scale && clear_ahead && !flanked {
                    action.fire = pulse(true, self.prev_fire);
                    action.forward = true;
                    action.left = false;
                    action.right = false;
                    action.thought = Some("toro".into());
                }
            }
            "mine" => {
                let far_enough = self
                    .my_mines
                    .iter()
                    .all(|p| (p.0 - me.x).hypot(p.1 - me.y) > 1.4 * scale);
                // the mine ejects out of the rear, so it is only a trap if the
                // enemy is behind us or closing fast
                let behind = angle_diff(me.a, enemy_ang).abs() > 75.0;
                let closing = self
                    .enemy_vel
                    .get(&enemy.id)
                    .map_or(false, |v| v.0 * (me.x - enemy.x) + v.1 * (me.y - enemy.y) > 0.0);
                // They take 20 ticks to arm, so never drop one on top of the
                // enemy; otherwise lay them along the route they will chase us
                // down, which is where a rear-ejected mine lands. A corridor is
                // worth a mine even when they are not yet behind us, because
                // there is no way around it.
                let (mcx, mcy) = world.cell_of(me.x, me.y);
                let chokepoint = world.open_edges(mcx, mcy) <= 2;
                if obs.me.mines_left > 0
                    && d_enemy < 3.5 * scale
                    && d_enemy > 1.2 * scale
                    && (behind || closing || chokepoint)
                    && far_enough
                    && obs.tick.saturating_sub(self.last_mine_tick) > 35
                {
                    action.fire = pulse(true, self.prev_fire);
                    self.last_mine_tick = obs.tick;
                    // mine pops out behind us
                    let (bx, by) = angle_vec(norm_angle(me.a + 180.0));
                    self.my_mines.push((me.x + bx * 0.5 * scale, me.y + by * 0.5 * scale));
                    action.thought = Some("mine".into());
                }
            }
            "remote" => {
                if obs.me.my_rc_missile.is_none() {
                    if diff.abs() < 20.0 && los && d_enemy > 1.2 * scale
                        && obs.tick.saturating_sub(self.last_shot_tick) > 25
                    {
                        action.fire = pulse(true, self.prev_fire);
                        self.last_shot_tick = obs.tick;
                        action.thought = Some("remote launch".into());
                    } else if los {
                        action.left = diff < -4.0;
                        action.right = diff > 4.0;
                        action.thought = Some("remote aim".into());
                    }
                }
            }
            "homing" => {
                if obs.tick.saturating_sub(self.last_shot_tick) > 40 {
                    // The first 50 ticks are blind, so point it down the maze
                    // path to the enemy rather than at a wall: it needs to end
                    // up nearer them than to us when the lock kicks in.
                    let (wx, wy) = world.next_waypoint(me.x, me.y, enemy.x, enemy.y);
                    let along = angle_diff(me.a, vec_to_angle(wx - me.x, wy - me.y)).abs();
                    let open = corridor_clear(world, me, 0.6 * scale, ts)
                        && (los || along < 30.0);
                    if open {
                        action.fire = pulse(true, self.prev_fire);
                        self.last_shot_tick = obs.tick;
                        action.thought = Some("homing".into());
                    } else {
                        action.left = along > 6.0 && angle_diff(me.a, vec_to_angle(wx - me.x, wy - me.y)) < 0.0;
                        action.right = along > 6.0 && angle_diff(me.a, vec_to_angle(wx - me.x, wy - me.y)) > 0.0;
                        action.thought = Some("homing aim".into());
                    }
                }
            }
            "frag" => {
                if allow_round {
                    action.fire = pulse(true, self.prev_fire);
                    self.last_shot_tick = obs.tick;
                    action.thought = Some("frag".into());
                }
            }
            _ => {
                // plain bullet / gatling start
                if weapon == "gatling" {
                    if los && diff.abs() < 18.0 && d_enemy < 4.0 * scale {
                        action.fire = true;
                        self.gatling_wanted = true;
                        action.left = diff < -4.0;
                        action.right = diff > 4.0;
                        action.thought = Some("gatling start".into());
                    }
                    return;
                }
                if allow_round {
                    action.fire = pulse(true, self.prev_fire);
                    self.last_shot_tick = obs.tick;
                    action.thought = Some("fire".into());
                }
            }
        }
        let _ = unit;
    }
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

/// First tick at which simply holding still gets us killed (0 = survives the horizon).
fn stay_hit_tick(
    world: &World,
    unit: f64,
    ts: f64,
    wall_r: f64,
    me: &Tank,
    threats: &[Threat],
) -> usize {
    let mut t = *me;
    for tick in 1..=HORIZON {
        t.step(Keys::default(), world, unit, wall_r);
        if let Some(k) = tick_danger(tick, &t, ts, threats) {
            if k > 0.0 {
                return tick;
            }
        }
    }
    0
}

/// True when a threat's closest approach arrives from inside `half_arc` degrees
/// of our heading, i.e. where the horns can bat it away.
fn frontal_threat(th: &Threat, me: &Tank, half_arc: f64) -> bool {
    let mut best = f64::INFINITY;
    let mut at = (0.0f64, 0.0f64);
    for p in &th.pts {
        let d = (p.0 - me.x).hypot(p.1 - me.y);
        if d < best {
            best = d;
            at = *p;
        }
    }
    if !best.is_finite() {
        return false;
    }
    let a = vec_to_angle(at.0 - me.x, at.1 - me.y);
    angle_diff(me.a, a).abs() <= half_arc
}

fn polyline_dist(t: &Tank, ld: &LineDanger) -> f64 {
    let mut best = f64::INFINITY;
    for seg in ld.pts.windows(2) {
        let d = dist_point_segment(t.x, t.y, seg[0][0], seg[0][1], seg[1][0], seg[1][1]);
        if d < best {
            best = d;
        }
    }
    if best < 14.0 {
        -1.0
    } else {
        (best - 14.0) / 60.0
    }
}

/// Returns Some(k): k > 0 means a lethal hit; k <= 0 is a soft proximity cost.
fn tick_danger(tick: usize, t: &Tank, ts: f64, threats: &[Threat]) -> Option<f64> {
    if tick == 0 || tick > THREAT_SIM_TICKS {
        return None;
    }
    let i = tick - 1;
    let mut soft = 0.0f64;
    let mut any = false;
    for th in threats {
        let Some(p) = th.pts.get(i) else { continue };
        let dx = p.0 - t.x;
        let dy = p.1 - t.y;
        let d2 = dx * dx + dy * dy;
        if d2 > 90.0 * 90.0 {
            continue;
        }
        any = true;
        if point_hits_tank(p.0, p.1, t, ts, 1.5 + th.inflate) {
            return Some(1.0);
        }
        let d = point_tank_dist_sq(p.0, p.1, t, ts).sqrt();
        let band = 26.0;
        if d < band {
            soft -= (band - d) / band;
        }
    }
    if any {
        Some(soft)
    } else {
        None
    }
}

fn own_round_soon(th: &Threat, me: &Tank, ts: f64, ticks: usize) -> bool {
    for i in 0..ticks.min(th.pts.len()) {
        if point_hits_tank(th.pts[i].0, th.pts[i].1, me, ts, 3.0) {
            return true;
        }
    }
    false
}

fn incoming_soon(threats: &[Threat], me: &Tank, ts: f64, ticks: usize) -> bool {
    for th in threats {
        for i in 0..ticks.min(th.pts.len()) {
            if point_hits_tank(th.pts[i].0, th.pts[i].1, me, ts, 3.0) {
                return true;
            }
        }
    }
    false
}

fn corridor_clear(world: &World, me: &Tank, len: f64, ts: f64) -> bool {
    let (dx, dy) = angle_vec(me.a);
    let steps = 8;
    for i in 1..=steps {
        let s = len * i as f64 / steps as f64;
        if world.deepest_circle_pen(me.x + dx * s, me.y + dy * s, 40.0 * ts).is_some() {
            return false;
        }
    }
    true
}

fn build_static_dangers(obs: &TickObservation, my_mines: &[(f64, f64)], ts: f64) -> Vec<(f64, f64, f64)> {
    let mut v = Vec::new();
    for m in &obs.mines {
        // A stepped-on mine bursts into 40 fragments once the tank leaves its
        // circle, so the whole shrapnel cloud becomes off limits, not just the
        // trigger radius.
        let r = if m.armed || m.countdown {
            FRAG_REACH * obs.maze.scale
        } else {
            m.trigger_radius.max(8.0) + 45.0 * ts
        };
        v.push((m.x, m.y, r));
    }
    for &(x, y) in my_mines {
        if !obs.mines.iter().any(|m| (m.x - x).hypot(m.y - y) < 6.0) {
            v.push((x, y, 10.0 + 45.0 * ts));
        }
    }
    v
}

fn build_line_dangers(obs: &TickObservation, world: &World, unit: f64) -> Vec<LineDanger> {
    let mut v = Vec::new();
    for l in &obs.lasers {
        if l.owner != obs.me.id {
            v.push(LineDanger { pts: l.points.clone(), t0: 1, t1: 10, hard: true });
        }
    }
    for a in &obs.aimers {
        if a.owner != obs.me.id {
            v.push(LineDanger { pts: a.points.clone(), t0: 1, t1: 8, hard: false });
        }
    }
    for d in &obs.death_rays {
        if d.owner == obs.me.id {
            continue;
        }
        let start = match d.phase.as_str() {
            "charging" => 15u32.saturating_sub(d.tick).max(1) as usize,
            _ => 1,
        };
        let end = start + 30;
        let pts = vec![d.origin, d.end];
        let _ = (world, unit);
        v.push(LineDanger { pts, t0: start, t1: end, hard: true });
    }
    v
}

fn build_threats(
    obs: &TickObservation,
    world: &World,
    unit: f64,
    enemies: &[&TankObs],
) -> Vec<Threat> {
    let mut v: Vec<Threat> = Vec::new();
    let n = THREAT_SIM_TICKS;

    for b in &obs.bullets {
        let mut s = Bullet { x: b.x, y: b.y, vx: b.vx, vy: b.vy };
        let mut pts = Vec::with_capacity(n);
        for _ in 0..n {
            bullet_step(&mut s, world);
            pts.push((s.x, s.y));
        }
        v.push(Threat { pts, inflate: 0.0, owner: b.owner });
    }

    for p in &obs.projectiles {
        let mut s = Bullet { x: p.x, y: p.y, vx: p.vx, vy: p.vy };
        let mut pts = Vec::with_capacity(n);
        match p.kind.as_str() {
            "fragment" => {
                for _ in 0..n {
                    if fragment_step(&mut s, world) && s.vx == 0.0 && s.vy == 0.0 {
                        break;
                    }
                    pts.push((s.x, s.y));
                }
            }
            "homing" => {
                // After 50 blind ticks it tracks the nearest living tank by maze
                // shortest path. Ours may come back for us; theirs almost always
                // picks us in a duel, so model both branches for our own missile
                // and the hunting-us branch for theirs.
                let enemy_tgt = p
                    .target
                    .and_then(|id| enemies.iter().find(|e| e.id == id).copied())
                    .or_else(|| enemies.first().copied())
                    .map(|e| (e.x, e.y));
                let mine = (obs.me.x, obs.me.y);
                let origin = s;
                let primary = if p.owner == obs.me.id { enemy_tgt } else { None };
                for i in 0..n {
                    if i >= 50 {
                        let t = primary.unwrap_or(mine);
                        let (wx, wy) = world.next_waypoint(s.x, s.y, t.0, t.1);
                        let want = vec_to_angle(wx - s.x, wy - s.y);
                        let cur = vec_to_angle(s.vx, s.vy);
                        let d = angle_diff(cur, want).clamp(-15.0, 15.0);
                        let sp = (s.vx.hypot(s.vy)).max(4.5 * unit);
                        let (dx, dy) = angle_vec(norm_angle(cur + d));
                        s.vx = dx * sp;
                        s.vy = dy * sp;
                    }
                    bullet_step(&mut s, world);
                    pts.push((s.x, s.y));
                }
                if p.owner == obs.me.id {
                    let mut s2 = origin;
                    let mut pts2 = Vec::with_capacity(n);
                    for i in 0..n {
                        if i >= 50 {
                            let (wx, wy) = world.next_waypoint(s2.x, s2.y, mine.0, mine.1);
                            let want = vec_to_angle(wx - s2.x, wy - s2.y);
                            let cur = vec_to_angle(s2.vx, s2.vy);
                            let d = angle_diff(cur, want).clamp(-15.0, 15.0);
                            let sp = (s2.vx.hypot(s2.vy)).max(4.5 * unit);
                            let (dx, dy) = angle_vec(norm_angle(cur + d));
                            s2.vx = dx * sp;
                            s2.vy = dy * sp;
                        }
                        bullet_step(&mut s2, world);
                        pts2.push((s2.x, s2.y));
                    }
                    v.push(Threat { pts: pts2, inflate: 0.0, owner: p.owner });
                }
            }
            _ => {
                for _ in 0..n {
                    bullet_step(&mut s, world);
                    pts.push((s.x, s.y));
                }
            }
        }
        if !pts.is_empty() {
            v.push(Threat { pts, inflate: 0.0, owner: p.owner });
        }
    }

    // Keep the threats that actually come near us; drop the rest to stay fast.
    let me = &obs.me;
    v.retain(|t| {
        t.pts.iter().any(|p| (p.0 - me.x).hypot(p.1 - me.y) < 200.0)
    });
    v
}

/// Infer the keys an enemy held last tick and roll its tank forward through the
/// maze. Keys are assumed held for ENEMY_HOLD ticks, after which the tank coasts
/// to a stop (long-range bank shots aim at where it can plausibly be).
const ENEMY_HOLD: usize = 16;
/// How far a frag's 40 fragments carry before a wall stops them, in `scale`.
const FRAG_REACH: f64 = 1.45;

fn enemy_paths(
    world: &World,
    unit: f64,
    ts: f64,
    enemies: &[&TankObs],
    prev: &HashMap<usize, (f64, f64, f64)>,
) -> HashMap<usize, Vec<Tank>> {
    let mut out = HashMap::new();
    for e in enemies {
        let mut keys = Keys::default();
        if let Some(p) = prev.get(&e.id) {
            let (hx, hy) = angle_vec(p.2);
            let along = (e.x - p.0) * hx + (e.y - p.1) * hy;
            if along > 0.55 * 4.0 * unit {
                keys.forward = true;
            } else if along < -0.55 * 2.5 * unit {
                keys.backward = true;
            }
            let da = angle_diff(p.2, e.angle);
            if da < -4.0 {
                keys.left = true;
            } else if da > 4.0 {
                keys.right = true;
            }
        }
        let mut t = Tank { x: e.x, y: e.y, a: e.angle };
        let mut v = Vec::with_capacity(SHOT_SIM_TICKS + 2);
        v.push(t);
        for i in 0..SHOT_SIM_TICKS {
            if i < ENEMY_HOLD {
                t.step(keys, world, unit, 55.0 * ts);
            }
            v.push(t);
        }
        out.insert(e.id, v);
    }
    out
}

fn enemy_at(paths: &HashMap<usize, Vec<Tank>>, e: &TankObs, tick: usize) -> Tank {
    match paths.get(&e.id) {
        Some(v) => v[tick.min(v.len() - 1)],
        None => Tank { x: e.x, y: e.y, a: e.angle },
    }
}

fn evaluate_shots(
    obs: &TickObservation,
    world: &World,
    unit: f64,
    ts: f64,
    me: &Tank,
    enemies: &[&TankObs],
    paths: &HashMap<usize, Vec<Tank>>,
) -> Vec<Shot> {
    let mut angles: Vec<f64> = (0..36).map(|i| i as f64 * 10.0).collect();
    angles.push(me.a);
    let muzzle = 0.28125 * world.scale;
    let speed = 4.5 * unit;
    let mut out = Vec::with_capacity(angles.len());

    for &ang in &angles {
        let (dx, dy) = angle_vec(ang);
        let mut b = Bullet {
            x: me.x + dx * muzzle,
            y: me.y + dy * muzzle,
            vx: dx * speed,
            vy: dy * speed,
        };
        let mut hit_tick = 0usize;
        let mut hit_enemy = usize::MAX;
        let mut self_tick = 0usize;
        let mut near = f64::INFINITY;
        for t in 1..=SHOT_SIM_TICKS {
            bullet_step(&mut b, world);
            if self_tick == 0 && t <= SELF_CHECK_TICKS && point_hits_tank(b.x, b.y, me, ts, 2.5) {
                self_tick = t;
            }
            for e in enemies {
                let et = enemy_at(paths, e, t);
                let d = point_tank_dist_sq(b.x, b.y, &et, ts).sqrt();
                if d < near {
                    near = d;
                }
                if hit_tick == 0 && point_hits_tank(b.x, b.y, &et, ts, -1.0) {
                    hit_tick = t;
                    hit_enemy = e.id;
                }
            }
            if hit_tick > 0 {
                break;
            }
        }
        out.push(Shot { angle: ang, hit_tick, enemy: hit_enemy, self_tick, near });
    }
    let _ = obs;
    out
}

/// A frag bursts on contact and its 40 fragments reach roughly `1.45 * scale`
/// before a wall stops them, so the shot is only safe if the burst point is
/// already out of reach or we can get clear of it before the parent arrives.
fn frag_escape_ok(
    world: &World,
    unit: f64,
    ts: f64,
    me: &Tank,
    bp: (f64, f64),
    hit_tick: usize,
) -> bool {
    let reach = FRAG_REACH * world.scale;
    if (bp.0 - me.x).hypot(bp.1 - me.y) >= reach || !world.clear_los(bp.0, bp.1, me.x, me.y) {
        return true;
    }
    let n = hit_tick.min(60);
    if n == 0 {
        return false;
    }
    for keys in [
        Keys { forward: true, ..Keys::default() },
        Keys { backward: true, ..Keys::default() },
    ] {
        let mut t = *me;
        for _ in 0..n {
            t.step(keys, world, unit, 55.0 * ts);
        }
        if (bp.0 - t.x).hypot(bp.1 - t.y) >= reach || !world.clear_los(bp.0, bp.1, t.x, t.y) {
            return true;
        }
    }
    false
}

fn fire_option(
    obs: &TickObservation,
    world: &World,
    unit: f64,
    ts: f64,
    me: &Tank,
    enemies: &[&TankObs],
    paths: &HashMap<usize, Vec<Tank>>,
    keys: Keys,
    strict: bool,
    self_horizon: usize,
    friends: &[Tank],
    why: &mut &'static str,
) -> Option<(Shot, Bullet, Option<(f64, f64)>)> {
    if obs.me.live_bullets >= obs.me.max_bullets {
        *why = "full";
        return None;
    }
    let enemy = *enemies.first()?;
    let mut p1 = *me;
    p1.step(keys, world, unit, 55.0 * ts);
    let (dx, dy) = angle_vec(p1.a);
    let muzzle = 0.28125 * world.scale;
    let speed = 4.5 * unit;
    let start = Bullet {
        x: p1.x + dx * muzzle,
        y: p1.y + dy * muzzle,
        vx: dx * speed,
        vy: dy * speed,
    };
    let mut b = start;
    let mut hit_tick = 0usize;
    let mut hit_enemy = usize::MAX;
    let mut self_tick = 0usize;
    let mut near = f64::INFINITY;
    let mut burst: Option<(f64, f64)> = None;
    for t in 1..=SHOT_SIM_TICKS {
        bullet_step(&mut b, world);
        if self_tick == 0
            && t <= self_horizon
            && (point_hits_tank(b.x, b.y, me, ts, 2.5)
                || point_hits_tank(b.x, b.y, &p1, ts, 2.5)
                || friends.iter().any(|f| point_hits_tank(b.x, b.y, f, ts, 2.5)))
        {
            self_tick = t;
        }
        for e in enemies {
            let et = enemy_at(paths, e, t);
            let d = point_tank_dist_sq(b.x, b.y, &et, ts).sqrt();
            if d < near {
                near = d;
            }
            if hit_tick == 0 && point_hits_tank(b.x, b.y, &et, ts, -1.0) {
                hit_tick = t;
                hit_enemy = e.id;
            }
        }
        if hit_tick > 0 {
            burst = Some((b.x, b.y));
            break;
        }
    }
    if self_tick != 0 {
        *why = "self";
        return None;
    }
    let d_enemy = (enemy.x - p1.x).hypot(enemy.y - p1.y);
    let los = world.clear_los(p1.x, p1.y, enemy.x, enemy.y);
    let direct = hit_tick > 0 && hit_tick <= if strict { 45 } else { 90 };
    let tol = 30.0 * ts + 2.0 + 0.06 * d_enemy;
    if !(direct || (!strict && near <= tol && los)) {
        *why = if hit_tick > 0 { "slow" } else if !los { "nolos" } else { "wide" };
        return None;
    }
    if obs.me.weapon == "frag" {
        if let Some(bp) = burst {
            if !frag_escape_ok(world, unit, ts, &p1, bp, hit_tick) {
                *why = "burst";
                return None;
            }
        }
    }
    *why = "ok";
    Some((Shot { angle: p1.a, hit_tick, enemy: hit_enemy, self_tick, near }, start, burst))
}

/// Mirror of the engine's laser aimer: one reflection, `len` total length.
fn laser_trace(world: &World, x: f64, y: f64, ang: f64, len: f64) -> Vec<[f64; 2]> {
    let mut pts = vec![[x, y]];
    let (mut px, mut py) = (x, y);
    let (mut dx, mut dy) = angle_vec(ang);
    let mut left = len;
    for _ in 0..2 {
        if left <= 0.0 {
            break;
        }
        match world.ray_first_hit(px, py, dx, dy, left) {
            Some((d, nx, ny)) => {
                px += dx * d;
                py += dy * d;
                pts.push([px, py]);
                left -= d;
                let dot = dx * nx + dy * ny;
                dx -= 2.0 * dot * nx;
                dy -= 2.0 * dot * ny;
            }
            None => {
                pts.push([px + dx * left, py + dy * left]);
                left = 0.0;
            }
        }
    }
    pts
}

fn path_dist_to(pts: &[[f64; 2]], x: f64, y: f64) -> f64 {
    let mut best = f64::INFINITY;
    for seg in pts.windows(2) {
        let d = dist_point_segment(x, y, seg[0][0], seg[0][1], seg[1][0], seg[1][1]);
        if d < best {
            best = d;
        }
    }
    best
}

fn pick_best_shot(shots: &[Shot], cur: f64) -> Option<&Shot> {
    let mut best: Option<&Shot> = None;
    let mut best_cost = f64::INFINITY;
    for s in shots {
        if s.hit_tick == 0 || s.self_tick != 0 {
            continue;
        }
        let turn = (angle_diff(cur, s.angle) / 10.0).round().abs();
        let cost = s.hit_tick as f64 + turn * 2.5;
        if cost < best_cost {
            best_cost = cost;
            best = Some(s);
        }
    }
    best
}
