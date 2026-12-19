//! TT-Bot: Tank Trouble (pure 4399 v4.0) heuristic combat AI.

#![allow(clippy::too_many_arguments)]

use std::io::{self, BufRead, BufWriter, Write};

mod maze;
mod protocol;
mod vec;

use maze::Maze;
use protocol::*;
use vec::*;

const HORIZON: usize = 22;
const SCAN_TICKS: usize = 56;

#[derive(Clone, Debug)]
struct Cfg {
    w_hit: f64,
    w_soft: f64,
    soft_falloff: f64,
    aim_tol: f64,
    blocked_pen: f64,
    w_clear: f64,
    w_prog: f64,
    w_los: f64,
    w_dist_band: f64,
    band_lo: f64,
    band_hi: f64,
    w_close: f64,
    sweep_n: i32,
    sweep_ticks: usize,
    self_margin: f64,
    max_t: usize,
}

impl Default for Cfg {
    fn default() -> Cfg {
        let envf = |k: &str, d: f64| -> f64 {
            std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
        };
        Cfg {
            w_hit: 200.0,
            w_soft: 1.0,
            soft_falloff: 12.0,
            aim_tol: envf("TTBOT_AIMTOL", 0.70),
            blocked_pen: 2.0,
            w_clear: 26.0,
            w_prog: 1.2,
            w_los: 2.5,
            w_dist_band: 1.2,
            band_lo: 1.4,
            band_hi: 3.2,
            w_close: 3.0,
            sweep_n: 24,
            sweep_ticks: 20,
            self_margin: envf("TTBOT_SELFM", 7.0),
            max_t: envf("TTBOT_MAXT", 24.0) as usize,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Shot {
    angle: f64,
    t_hit: usize,
    miss: f64,
    score: f64,
    bounces: i32,
}

struct Threat {
    pts: Vec<V2>,
    r: f64,
}

#[derive(Clone, Copy, Debug)]
struct SimState {
    p: V2,
    a: f64,
}

struct Params {
    s: f64,
    w: usize,
    h: usize,
    ts: f64,
    body_r: f64,
    r_col: f64,
    fwd_v: f64,
    back_v: f64,
    muzzle: f64,
    bs: f64,
}

fn step_tank(m: &Maze, st: &mut SimState, turn: i8, mv: i8, pr: &Params) -> bool {
    let na = (st.a + turn as f64 * 10.0).rem_euclid(360.0);
    let sp = match mv {
        1 => pr.fwd_v,
        -1 => -pr.back_v,
        _ => 0.0,
    };
    let mut blocked = false;
    if sp.abs() > 1e-9 {
        let d = dir_of(na).mul(sp);
        let np = st.p.add(d);
        let cl0 = m.clr(st.p);
        let cl1 = m.clr(np);
        // hard floor: never plan into wall contact; if already too close only allow
        // moves that increase clearance (the engine itself forbids free motion there)
        let limit = pr.r_col;
        let limit = if cl0 < limit { cl0 } else { limit };
        // 1px tolerance so that sliding along a wall stays possible
        let tol = 1.0;
        if cl1 >= limit - tol {
            st.p = np;
            if cl1 < pr.r_col {
                blocked = true;
            }
        } else {
            blocked = true;
            let np_x = V2::new(np.x, st.p.y);
            let np_y = V2::new(st.p.x, np.y);
            let clx = m.clr(np_x);
            let cly = m.clr(np_y);
            let okx = clx >= limit - tol;
            let oky = cly >= limit - tol;
            if okx && (!oky || d.x.abs() >= d.y.abs()) {
                st.p = np_x;
            } else if oky {
                st.p = np_y;
            }
        }
    }
    st.a = na;
    blocked
}

struct Bot {
    maze: Maze,
    cfg: Cfg,
    round: u64,
    prev_fire: bool,
    tick: u64,
    mines: Vec<V2>,
    hist: Vec<(usize, V2, V2, u8)>,
    last_pos: V2,
    threats: Vec<Threat>,
    lines: Vec<(V2, V2, f64)>,
    nofire: bool,
    log: Option<std::fs::File>,
    dump: Option<std::fs::File>,
    aim_hold: u8,
    wseed: u64,
    dodge_dir: f64,
    risk_nav: f64,
    dodge_until: u64,
    last_angle: f64,
}

impl Bot {
    fn new() -> Bot {
        let openf = |k: &str| {
            std::env::var(k).ok().and_then(|p| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(p)
                    .ok()
            })
        };
        Bot {
            maze: Maze::default(),
            cfg: Cfg::default(),
            round: 0,
            prev_fire: false,
            tick: 0,
            mines: Vec::new(),
            hist: Vec::new(),
            last_pos: V2::new(-1.0, -1.0),
            threats: Vec::new(),
            lines: Vec::new(),
            nofire: std::env::var("TTBOT_NOFIRE").is_ok(),
            log: openf("TTBOT_LOG"),
            dump: openf("TTBOT_DUMP"),
            aim_hold: 0,
            wseed: 3,
            dodge_dir: 0.0,
            risk_nav: 0.0,
            dodge_until: 0,
            last_angle: 0.0,
        }
    }

    fn lg(&mut self, msg: &str) {
        if let Some(f) = self.log.as_mut() {
            let _ = writeln!(f, "{}", msg);
        }
    }

    fn vel_of(&self, id: usize) -> V2 {
        for h in &self.hist {
            if h.0 == id {
                if h.3 < 2 {
                    return V2::new(0.0, 0.0);
                }
                return h.2;
            }
        }
        V2::new(0.0, 0.0)
    }

    fn hist_upd(&mut self, id: usize, pos: V2) {
        for h in self.hist.iter_mut() {
            if h.0 == id {
                let inst = pos.sub(h.1);
                let alpha = 0.6;
                h.2 = h.2.mul(1.0 - alpha).add(inst.mul(alpha));
                h.1 = pos;
                h.3 = (h.3 + 1).min(8);
                return;
            }
        }
        self.hist.push((id, pos, V2::new(0.0, 0.0), 0));
    }

    fn pred(&self, p: V2, id: usize, t: usize, pr: &Params) -> V2 {
        let v = self.vel_of(id);
        let q = p.add(v.mul(t as f64));
        V2::new(
            clampf(q.x, pr.s * 0.18, pr.s * (pr.w as f64 - 0.18)),
            clampf(q.y, pr.s * 0.18, pr.s * (pr.h as f64 - 0.18)),
        )
    }

    fn push_threat(&mut self, p: V2, v: V2, r: f64) {
        let sp = v.len();
        if sp < 1e-6 {
            return;
        }
        let mut p = p;
        let mut v = v;
        let mut pts = Vec::with_capacity(HORIZON);
        for _ in 0..HORIZON {
            self.maze.advance_bullet(&mut p, &mut v, sp);
            pts.push(p);
        }
        self.threats.push(Threat { pts, r });
    }

    fn build_threats(&mut self, obs: &TickObservation, pr: &Params) {
        self.threats.clear();
        self.lines.clear();
        for b in &obs.bullets {
            self.push_threat(V2::new(b.x, b.y), V2::new(b.vx, b.vy), 0.0);
        }
        for pj in &obs.projectiles {
            let mut v = V2::new(pj.vx, pj.vy);
            if v.len() < 1e-6 {
                v = dir_of(pj.angle).mul(pr.bs);
            }
            let r = match pj.kind.as_str() {
                "fragment" => 1.0,
                "frag" => 1.6,
                "gatling" => 0.0,
                "homing" => 1.6,
                "remote" => 2.0,
                _ => 1.0,
            };
            self.push_threat(V2::new(pj.x, pj.y), v, r);
        }
        if std::env::var("TTBOT_NOAIMTH").is_err() {
            for e in &obs.tanks {
                if !e.alive || e.id == obs.me.id || e.control_locked {
                    continue;
                }
                for da in [0.0f64, -10.0, 10.0] {
                    let ang = (e.angle + da).rem_euclid(360.0);
                    let d = dir_of(ang);
                    let mz = V2::new(e.x, e.y).add(d.mul(pr.muzzle));
                    let mut p = mz;
                    let mut v = d.mul(pr.bs);
                    let mut near = false;
                    for _ in 0..24 {
                        self.maze.advance_bullet(&mut p, &mut v, pr.bs);
                        if p.dist(V2::new(obs.me.x, obs.me.y)) < pr.body_r + 8.0 {
                            near = true;
                            break;
                        }
                    }
                    if near {
                        self.push_threat(mz, d.mul(pr.bs), 0.0);
                    }
                }
            }
        }
        for lz in &obs.lasers {
            for w2 in lz.points.windows(2) {
                self.lines
                    .push((V2::new(w2[0][0], w2[0][1]), V2::new(w2[1][0], w2[1][1]), 1.2));
            }
        }
        for dr in &obs.death_rays {
            self.lines.push((
                V2::new(dr.origin[0], dr.origin[1]),
                V2::new(dr.end[0], dr.end[1]),
                3.0,
            ));
        }
        for mn in &obs.mines {
            let r = if mn.countdown {
                1.20 * pr.s
            } else if mn.armed {
                1.00 * pr.s
            } else {
                0.40 * pr.s
            };
            self.lines.push((V2::new(mn.x, mn.y), V2::new(mn.x, mn.y), r));
        }
        for mp in &self.mines {
            self.lines.push((*mp, *mp, 0.40 * pr.s));
        }
    }

    fn danger_at(&self, p: V2, t: usize, body_r: f64) -> (f64, bool) {
        let mut worst = 0.0f64;
        let mut hit = false;
        let fo = self.cfg.soft_falloff;
        for th in &self.threats {
            if t == 0 || t > th.pts.len() {
                continue;
            }
            let d = p.dist(th.pts[t - 1]) - th.r;
            if d <= body_r {
                hit = true;
                worst = worst.max(1.0);
            } else {
                let x = (d - body_r) / fo;
                if x < 2.0 {
                    let sev = 1.0 - x / 2.0;
                    worst = worst.max(sev * sev * 0.5);
                }
            }
        }
        for (a, b, r) in &self.lines {
            let d = dist_point_seg(p, *a, *b) - r;
            if d <= body_r {
                hit = true;
                worst = worst.max(1.0);
            } else {
                let x = (d - body_r) / fo;
                if x < 2.0 {
                    let sev = 1.0 - x / 2.0;
                    worst = worst.max(sev * sev * 0.8);
                }
            }
        }
        (worst, hit)
    }

    fn scan_angles(
        &self,
        myp: V2,
        mya: f64,
        enemies: &[&TankObs],
        pr: &Params,
    ) -> [Option<Shot>; 37] {
        let mut out: [Option<Shot>; 37] = [None; 37];
        if enemies.is_empty() {
            return out;
        }
        let mut rows: Vec<Vec<V2>> = Vec::with_capacity(enemies.len());
        for e in enemies {
            let mut row = Vec::with_capacity(SCAN_TICKS + 1);
            for t in 0..=SCAN_TICKS {
                row.push(self.pred(V2::new(e.x, e.y), e.id, t, pr));
            }
            rows.push(row);
        }
        let hit_r = pr.body_r;
        for (ki, k) in (-18i32..=18).enumerate() {
            let ang = (mya + 10.0 * k as f64).rem_euclid(360.0);
            let dir = dir_of(ang);
            let mut p = myp.add(dir.mul(pr.muzzle));
            if self.maze.point_in_wall(p) {
                continue;
            }
            let mut v = dir.mul(pr.bs);
            let mut selfmin = f64::INFINITY;
            let mut best_miss = f64::INFINITY;
            let mut best_t = 0usize;
            let mut bounces = 0i32;
            let mut best_b = 0i32;
            for t in 1..=SCAN_TICKS {
                let sp = v.len();
                if sp < 1e-6 {
                    break;
                }
                if self.maze.advance_bullet(&mut p, &mut v, sp) {
                    bounces += 1;
                }
                if t >= 4 {
                    let ds = p.dist(myp) - pr.body_r;
                    if ds < selfmin {
                        selfmin = ds;
                    }
                }
                for row in rows.iter() {
                    let d = p.dist(row[t]);
                    if d < best_miss {
                        best_miss = d;
                        best_t = t;
                        best_b = bounces;
                    }
                }
                if best_miss < hit_r * 0.2 {
                    break;
                }
            }
            if best_t == 0
                || best_t > self.cfg.max_t
                || best_miss >= hit_r * self.cfg.aim_tol
                || selfmin < self.cfg.self_margin
            {
                continue;
            }
            // long self-return check
            let mut self_long = selfmin;
            let mut p2 = p;
            let mut v2 = v;
            let mut t = SCAN_TICKS;
            while t < 140 {
                t += 1;
                let sp = v2.len();
                if sp < 1e-6 {
                    break;
                }
                self.maze.advance_bullet(&mut p2, &mut v2, sp);
                let ds = p2.dist(myp) - pr.body_r;
                if ds < self_long {
                    self_long = ds;
                }
            }
            if self_long < self.cfg.self_margin {
                continue;
            }
            let score = (1.0 - best_miss / hit_r).max(0.0) * 10.0
                - best_t as f64 * 0.10
                - (10.0 / (self_long + 8.0)).min(2.5)
                - 5.0 * best_b as f64;
            out[ki] = Some(Shot {
                angle: ang,
                t_hit: best_t,
                miss: best_miss,
                score,
                bounces: best_b,
            });
        }
        out
    }

    fn nav_angle(&mut self, from: V2, to: V2) -> f64 {
        let (fx, fy) = self.maze.cell_of(from.x, from.y);
        let (tx, ty) = self.maze.cell_of(to.x, to.y);
        if (fx, fy) == (tx, ty) || self.maze.los(from, to) {
            return angle_of(to.sub(from));
        }
        self.maze.field_to(tx, ty);
        let (nx, ny) = self.maze.next_cell(fx, fy);
        let c = self.maze.center_of(nx, ny);
        angle_of(c.sub(from))
    }

    fn decide(&mut self, obs: &TickObservation) -> BotAction {
        if self.dump.is_some() {
            if let Ok(txt) = serde_json::to_string(&obs) {
                if let Some(d) = self.dump.as_mut() {
                    let _ = writeln!(d, "{}", txt);
                }
            }
        }
        let me = &obs.me;
        if obs.phase != "playing" || !me.alive {
            self.prev_fire = false;
            return BotAction::default();
        }
        let s = obs.maze.scale.max(1.0);
        let unit = s / 50.0;
        let ts = if me.tank_scale > 1e-9 {
            me.tank_scale
        } else {
            0.0055 * s
        };
        let rcol_m: f64 = std::env::var("TTBOT_RCOL")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(44.0);
        let pr = Params {
            s,
            w: obs.maze.width.max(1) as usize,
            h: obs.maze.height.max(1) as usize,
            ts,
            body_r: 55.0 * ts,
            r_col: rcol_m * ts,
            fwd_v: 4.0 * unit,
            back_v: 2.5 * unit,
            muzzle: 0.28125 * s,
            bs: 4.5 * unit,
        };
        self.tick = obs.tick;
        if obs.round != self.round {
            self.wseed = ((me.x as u64) ^ ((me.y as u64) << 7) ^ (obs.tick & 0xff)) % 13;
        }
        if self.maze.sync(obs.round, &obs.maze) {
            self.mines.clear();
        }
        if obs.round != self.round {
            self.round = obs.round;
            self.mines.clear();
            self.hist.clear();
            self.prev_fire = false;
            self.aim_hold = 0;
        }
        let myp = V2::new(me.x, me.y);
        let mya = me.angle;
        self.last_angle = mya;

        let mut enemies: Vec<&TankObs> = obs
            .tanks
            .iter()
            .filter(|t| {
                let same_team = match (me.team, t.team) {
                    (Some(a), Some(b)) => a == b,
                    _ => false,
                };
                t.alive && t.id != me.id && !same_team
            })
            .collect();
        for e in &enemies {
            self.hist_upd(e.id, V2::new(e.x, e.y));
        }
        enemies.sort_by(|a, b| {
            (a.x - me.x)
                .hypot(a.y - me.y)
                .total_cmp(&(b.x - me.x).hypot(b.y - me.y))
        });
        self.build_threats(obs, &pr);
        self.last_pos = myp;

        // ---- special modes -------------------------------------------------
        if let Some(rc) = &me.my_rc_missile {
            if !enemies.is_empty() {
                let ep = V2::new(enemies[0].x, enemies[0].y);
                let mp = V2::new(rc.x, rc.y);
                let want = self.nav_angle(mp, ep);
                let diff = adiff(rc.angle, want);
                let mut act = BotAction::new(false, false, diff < -5.0, diff > 5.0, false);
                if mp.dist(myp) < 1.0 * s && self.tick > 6 {
                    act.fire = true;
                    act.thought = Some("rc-cancel".into());
                    self.prev_fire = true;
                    return act;
                }
                self.prev_fire = false;
                return act;
            }
        }
        if let Some(frag) = &me.my_frag {
            if frag.can_detonate {
                let fp = V2::new(frag.x, frag.y);
                let mut want = false;
                if let Some(e) = enemies.first() {
                    let ep = V2::new(e.x, e.y);
                    if fp.dist(ep) < 1.5 * s && (fp.dist(myp) > 1.1 * s || !self.maze.los(fp, myp))
                    {
                        want = true;
                    }
                }
                if want && !self.prev_fire {
                    self.prev_fire = true;
                    let mut a = BotAction::new(false, false, false, false, true);
                    a.thought = Some("frag-boom".into());
                    return a;
                }
            }
        }

        // ---- aiming --------------------------------------------------------
        let shots = self.scan_angles(myp, mya, &enemies, &pr);
        let now_shot = shots[18].filter(|sh| sh.bounces <= 1);
        let mut best_raw: Option<Shot> = None;
        for sh in shots.iter() {
            if let Some(x) = sh {
                if best_raw.map_or(true, |b| x.score > b.score) {
                    best_raw = Some(*x);
                }
            }
        }
        let best_direct = shots
            .iter()
            .enumerate()
            .filter_map(|(i, sh)| sh.map(|x| (i, x)))
            .filter(|(_, sh)| sh.bounces <= 1)
            .max_by(|a, b| a.1.score.total_cmp(&b.1.score));
        let enemy = enemies.first().copied();
        let ep = enemy.map(|e| V2::new(e.x, e.y));
        let de = ep.map_or(1e9, |p| myp.dist(p));
        let dc = de / s;
        let has_los = ep.map_or(false, |p| self.maze.los(myp, p));

        // ---- desired heading ----------------------------------------------
        // Priority: recentre away from walls > align on a nearby firing solution >
        // face the enemy at a good range > close the distance > back off when close.
        let mut desired = mya;
        let mut aim_mode = false;
        let run_mode = std::env::var("TTBOT_RUN").is_ok();
        let clr_now = self.maze.clr(myp);
        let recenter = clr_now < 0.36 * s;
        let (ccx, ccy) = self.maze.cell_of(myp.x, myp.y);
        let cc = self.maze.center_of(ccx, ccy);
        if recenter {
            desired = angle_of(cc.sub(myp));
        }
        let rth: f64 = std::env::var("TTBOT_RETREAT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.9);
        let retreat = dc < rth || run_mode;
        if !retreat && !recenter {
            if let Some((_, sh)) = best_direct {
                if adiff(mya, sh.angle).abs() <= 40.0 {
                    desired = sh.angle;
                    aim_mode = true;
                }
            }
        }
        if !aim_mode && !recenter {
            if let Some(p) = ep {
                let bearing = angle_of(p.sub(myp));
                if run_mode {
                    let away = angle_of(myp.sub(p));
                    desired = self.sidestep(myp, away, &pr);
                } else if retreat {
                    desired = angle_of(myp.sub(p)) + 30.0;
                } else if !has_los || dc > 3.2 {
                    // no firing line yet: close the distance through the maze
                    desired = self.nav_angle(myp, p);
                } else {
                    // circle-strafe: sweep the bearing across the 10 degree aim lattice
                    let wseed = self.wseed; let period = 7 + (wseed % 7) as u64; let amp = 30.0 + (wseed % 5) as f64 * 5.0; let weave = if (self.tick / period) % 2 == 0 { amp } else { -amp };
                    desired = self.sidestep(myp, (bearing + weave).rem_euclid(360.0), &pr);
                }
            }
        }
        let desired = desired.rem_euclid(360.0);

        // ---- movement ------------------------------------------------------
        let (mut turn, mut mv, dodging) = self.pick_move(myp, mya, desired, aim_mode, dc, &pr);

        // ---- firing --------------------------------------------------------
        let mut fire = false;
        let mut thought = "";
        let mut lock_turn = false;
        match me.weapon.as_str() {
            "gatling" => {
                if me.gatling.active || me.gatling.spinning {
                    fire = true;
                    thought = "gatling-burst";
                    lock_turn = true;
                } else if let Some(p) = ep {
                    if adiff(mya, angle_of(p.sub(myp))).abs() < 14.0 && !self.prev_fire {
                        fire = true;
                        thought = "gatling-start";
                    }
                }
            }
            "death_ray" => {
                if let Some(p) = ep {
                    let want = angle_of(p.sub(myp));
                    let diff = adiff(mya, want);
                    turn = if diff > 3.0 {
                        1
                    } else if diff < -3.0 {
                        -1
                    } else {
                        0
                    };
                    mv = 0;
                    if diff.abs() < 8.0 && !self.prev_fire {
                        fire = true;
                        thought = "deathray";
                        lock_turn = true;
                    }
                }
            }
            "laser" => {
                if let Some(pts) = &me.my_aimer {
                    let mut hit = false;
                    for e in &enemies {
                        let ep2 = V2::new(e.x, e.y);
                        for w2 in pts.windows(2) {
                            if dist_point_seg(
                                ep2,
                                V2::new(w2[0][0], w2[0][1]),
                                V2::new(w2[1][0], w2[1][1]),
                            ) < pr.body_r * 1.05
                            {
                                hit = true;
                            }
                        }
                    }
                    if hit && !self.prev_fire {
                        fire = true;
                        thought = "laser-lock";
                        lock_turn = true;
                    }
                }
            }
            "homing" | "frag" | "remote" => {
                if let Some(p) = ep {
                    if de < 7.0 * s
                        && adiff(mya, angle_of(p.sub(myp))).abs() < 20.0
                        && !self.prev_fire
                        && self.safe_shot_path(myp, mya, &pr)
                    {
                        fire = true;
                        thought = "special-fire";
                    }
                }
            }
            "mine" => {
                if let Some(p) = ep {
                    let back = mya + 180.0;
                    if de < 3.0 * s
                        && adiff(back, angle_of(p.sub(myp))).abs() > 45.0
                        && !self.prev_fire
                    {
                        fire = true;
                        self.mines.push(myp.add(dir_of(back).mul(1.3 * s)));
                        thought = "mine-drop";
                    }
                }
            }
            _ => {
                // close-range snap shot: inside ~1.3 cells an imperfect lattice
                // alignment still lands inside the hull
                let snap = ep.map_or(false, |p| {
                    myp.dist(p) < 1.35 * s
                        && has_los
                        && adiff(mya, angle_of(p.sub(myp))).abs() < 13.0
                        && me.live_bullets < me.max_bullets
                        && self.safe_shot_path(myp, mya, &pr)
                });
                if (now_shot.is_some() || snap) && !self.prev_fire && !self.nofire {
                    fire = true;
                    thought = "aimed-shot";
                    lock_turn = !snap;
                }
            }
        }
        if lock_turn && fire && !dodging {
            turn = 0;
        }
        if dodging && self.prev_fire {
            // avoid the 1-tick rising-edge stall overriding the dodge
            turn = turn;
        }
        if self.aim_hold > 0 && !fire {
            self.aim_hold -= 1;
            turn = 0;
        }
        if fire {
            self.aim_hold = 1;
        }

        if self.log.is_some() {
            let mut ns = 0;
            for sh in shots.iter() {
                if let Some(x) = sh {
                    if x.bounces == 0 {
                        ns += 1;
                    }
                }
            }
            let msg = format!(
                "t={} pos=({:.1},{:.1}) a={:.0} turn={} mv={} fire={} ns={} de={:.0} dc={:.1} los={} des={:.0} dod={} risk={:.1} dd={:.0}",
                obs.tick, myp.x, myp.y, mya, turn, mv, fire, ns, de, dc, has_los, desired,
                if self.tick < self.dodge_until { 1 } else { 0 }, self.risk_nav, self.dodge_dir
            );
            let msg = format!(
                "{} | best={:?}",
                msg,
                best_raw.map(|b| (b.angle, b.miss.round(), b.t_hit, b.bounces))
            );
            self.lg(&msg);
        }
        self.prev_fire = fire;
        let mut act = BotAction::new(mv > 0, mv < 0, turn < 0, turn > 0, fire);
        if !thought.is_empty() {
            act.thought = Some(thought.to_string());
        }
        act
    }

    fn safe_shot_path(&self, myp: V2, ang: f64, pr: &Params) -> bool {
        let dir = dir_of(ang);
        let mut p = myp.add(dir.mul(pr.muzzle));
        let mut v = dir.mul(pr.bs);
        for t in 1..=40 {
            if t >= 4 && p.dist(myp) < pr.body_r + 4.0 {
                return false;
            }
            let sp = v.len();
            if sp < 1e-6 {
                return true;
            }
            self.maze.advance_bullet(&mut p, &mut v, sp);
        }
        true
    }

    /// Stable two-layer movement: dodge if threatened, otherwise aim or navigate.
    fn pick_move(
        &mut self,
        myp: V2,
        mya: f64,
        desired: f64,
        aim_mode: bool,
        dc: f64,
        pr: &Params,
    ) -> (i8, i8, bool) {
        // --- 1. is the intended motion safe for the next ~14 ticks? ---
        let mut risk_nav = 0.0f64;
        let mut worst_nav = 1e9f64;
        let (nav_turn, nav_mv) = self.drive_toward(mya, desired, 6.0, 55.0, 130.0);
        {
            let mut st = SimState { p: myp, a: mya };
            for t in 1..=18 {
                let (tt, mm) = if t == 1 {
                    (nav_turn, nav_mv)
                } else {
                    let d = adiff(st.a, desired);
                    (
                        if d > 6.0 {
                            1
                        } else if d < -6.0 {
                            -1
                        } else {
                            0
                        },
                        if d.abs() < 55.0 {
                            1
                        } else if d.abs() > 130.0 {
                            -1
                        } else {
                            0
                        },
                    )
                };
                step_tank(&self.maze, &mut st, tt, mm, pr);
                let (sev, hit) = self.danger_at(st.p, t, pr.body_r);
                risk_nav += sev;
                if hit {
                    risk_nav += 100.0;
                }
                if let Some(md) = self.min_threat_dist(st.p, t) {
                    if md < worst_nav {
                        worst_nav = md;
                    }
                }
            }
        }
        self.risk_nav = risk_nav;
        let threatened = risk_nav >= 100.0 || worst_nav < 7.0;
        if threatened || self.tick < self.dodge_until {
            if let Some((bt, bm)) = self.escape_beam(myp, mya, pr) {
                return (bt, bm, true);
            }
            if risk_nav >= 100.0 {
                if let Some(dir) = self.escape_dir(myp, mya, pr) {
                    self.dodge_dir = dir;
                    self.dodge_until = self.tick + 6;
                }
            }
            if self.tick < self.dodge_until {
                let dd = self.sidestep(myp, self.dodge_dir, pr);
                let (t2, m2) = self.drive_toward(mya, dd, 6.0, 55.0, 130.0);
                return (t2, m2, true);
            }
        }
        // --- 2. aiming: keep the turret on target and back away from the enemy ---
        if aim_mode {
            let d = adiff(mya, desired);
            let turn = if d > 6.0 {
                1
            } else if d < -6.0 {
                -1
            } else {
                0
            };
            let mv = if d.abs() > 60.0 {
                0
            } else if dc < 3.0 {
                -1
            } else {
                0
            };
            return (turn, mv, false);
        }
        // --- 3. navigate ---
        let d = self.sidestep(myp, desired, pr);
        let (t2, m2) = self.drive_toward(mya, d, 6.0, 55.0, 130.0);
        (t2, m2, false)
    }

    /// Beam search over (turn, move) action sequences minimising bullet risk.
    fn escape_beam(&self, myp: V2, mya: f64, pr: &Params) -> Option<(i8, i8)> {
        const DEPTH: usize = 10;
        const W: usize = 44;
        struct N {
            p: V2,
            a: f64,
            cost: f64,
            ft: i8,
            fm: i8,
        }
        let acts: [(i8, i8); 9] = [
            (-1, 1),
            (0, 1),
            (1, 1),
            (-1, 0),
            (0, 0),
            (1, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
        ];
        let mut beam = vec![N {
            p: myp,
            a: mya,
            cost: 0.0,
            ft: 0,
            fm: 0,
        }];
        let mut best_action: Option<(i8, i8)> = None;
        let mut best_cost = 1e18f64;
        for depth in 1..=DEPTH {
            let mut cand: Vec<N> = Vec::with_capacity(W * 9);
            for nd in &beam {
                for (t, m) in acts {
                    let mut st = SimState { p: nd.p, a: nd.a };
                    let bl = step_tank(&self.maze, &mut st, t, m, pr);
                    let (sev, hit) = self.danger_at(st.p, depth, pr.body_r + 4.0);
                    let mut cost = nd.cost + sev;
                    if hit {
                        cost += 100.0;
                    }
                    if bl {
                        cost += 1.2;
                    }
                    cand.push(N {
                        p: st.p,
                        a: st.a,
                        cost,
                        ft: if depth == 1 { t } else { nd.ft },
                        fm: if depth == 1 { m } else { nd.fm },
                    });
                }
            }
            cand.sort_by(|x, y| x.cost.total_cmp(&y.cost));
            let mut kept: Vec<N> = Vec::with_capacity(W);
            for c in cand.into_iter() {
                let mut dup = false;
                for k in &kept {
                    if (k.p.x - c.p.x).abs() < 2.5
                        && (k.p.y - c.p.y).abs() < 2.5
                        && adiff(k.a, c.a).abs() < 12.0
                    {
                        dup = true;
                        break;
                    }
                }
                if !dup {
                    kept.push(c);
                    if kept.len() >= W {
                        break;
                    }
                }
            }
            if kept.is_empty() {
                break;
            }
            // evaluate terminals
            for nd in &kept {
                let cl = self.maze.clr(nd.p).min(0.3 * pr.s) / (0.3 * pr.s);
                let disp = nd.p.dist(myp) / (0.6 * pr.s);
                let score = nd.cost - 2.0 * cl - 0.35 * disp.min(2.0);
                if score < best_cost {
                    best_cost = score;
                    best_action = Some((nd.ft, nd.fm));
                }
            }
            beam = kept;
        }
        best_action
    }

    fn min_threat_dist(&self, p: V2, t: usize) -> Option<f64> {
        let mut best = 1e9f64;
        for th in &self.threats {
            if t == 0 || t > th.pts.len() {
                continue;
            }
            let d = p.dist(th.pts[t - 1]) - th.r;
            if d < best {
                best = d;
            }
        }
        for (a, b, r) in &self.lines {
            let d = dist_point_seg(p, *a, *b) - r;
            if d < best {
                best = d;
            }
        }
        if best >= 1e9 {
            None
        } else {
            Some(best)
        }
    }

    /// Pick the heading that maximises survival over the next 12 ticks.
    fn escape_dir(&self, myp: V2, mya: f64, pr: &Params) -> Option<f64> {
        let mut best: Option<(f64, f64)> = None;
        for k in 0..24 {
            let dir = 15.0 * k as f64;
            let mut st = SimState { p: myp, a: mya };
            let mut risk = 0.0f64;
            let mut blk = 0;
            for t in 1..=18 {
                let d = adiff(st.a, dir);
                let tt = if d > 6.0 {
                    1
                } else if d < -6.0 {
                    -1
                } else {
                    0
                };
                let mm: i8 = if d.abs() < 55.0 {
                    1
                } else if d.abs() > 130.0 {
                    -1
                } else {
                    0
                };
                if step_tank(&self.maze, &mut st, tt, mm, pr) {
                    blk += 1;
                }
                let (sev, hit) = self.danger_at(st.p, t, pr.body_r);
                risk += sev;
                if hit {
                    risk += 100.0;
                }
            }
            let cl = self.maze.clr(st.p).min(0.3 * pr.s);
            let sc = -risk + 3.0 * cl / (0.3 * pr.s) - 2.0 * blk as f64 / 12.0
                - 2.0 * adiff(mya, dir).abs() / 180.0;
            if best.map_or(true, |(_, b)| sc > b) {
                best = Some((sc, dir));
            }
        }
        best.map(|b| b.1)
    }
}

fn mya_of(_p: V2, d: f64) -> f64 {
    d
}

fn drive_toward_of(_mya: f64, _d: f64) -> (i8, i8) {
    (0, 0)
}

impl Bot {
    fn drive_toward(&self, mya: f64, dir: f64, dz: f64, fwd_ang: f64, back_ang: f64) -> (i8, i8) {
        let d = adiff(mya, dir);
        let turn = if d > dz {
            1
        } else if d < -dz {
            -1
        } else {
            0
        };
        let mv = if d.abs() < fwd_ang {
            1
        } else if d.abs() > back_ang {
            -1
        } else {
            0
        };
        (turn, mv)
    }

    /// Is there room to drive `dir` from `p`?
    fn dir_clear(&self, p: V2, dir: f64, pr: &Params) -> bool {
        for f in [0.35, 0.65, 1.0] {
            let q = p.add(dir_of(dir).mul(f * pr.s));
            if self.maze.clr(q) < pr.r_col * 0.98 {
                return false;
            }
        }
        true
    }

    /// Steer around walls: if `dir` is blocked, find the closest clear direction.
    fn sidestep(&self, p: V2, dir: f64, pr: &Params) -> f64 {
        if self.dir_clear(p, dir, pr) {
            return dir;
        }
        for off in [
            30.0, -30.0, 60.0, -60.0, 90.0, -90.0, 120.0, -120.0, 150.0, -150.0, 180.0,
        ] {
            let cand = (dir + off).rem_euclid(360.0);
            if self.dir_clear(p, cand, pr) {
                return cand;
            }
        }
        dir
    }
}

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut line = String::with_capacity(16384);
    let mut bot = Bot::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains("\"end\"") {
            break;
        }
        let act = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            match serde_json::from_str::<TickObservation>(trimmed) {
                Ok(obs) => bot.decide(&obs),
                Err(_) => BotAction::default(),
            }
        }))
        .unwrap_or_default();
        if serde_json::to_writer(&mut writer, &act).is_err() {
            break;
        }
        if writer.write_all(b"\n").is_err() || writer.flush().is_err() {
            break;
        }
    }
}
