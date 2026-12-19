#![forbid(unsafe_code)]
//! Tank Trouble (4399 v4.0) bot: receding-horizon dodge planning + BFS navigation + weapon logic.
mod protocol;

use protocol::*;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufWriter, Write};

const H: usize = 22; // planning horizon (ticks)

#[derive(Clone, Copy)]
struct Act {
    f: bool,
    b: bool,
    l: bool,
    r: bool,
}
const IDLE: Act = Act { f: false, b: false, l: false, r: false };

fn ang_diff(a: f64, b: f64) -> f64 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}
fn dir_of(a: f64) -> (f64, f64) {
    let r = a.to_radians();
    (r.sin(), -r.cos())
}
fn vec_to_angle(dx: f64, dy: f64) -> f64 {
    dx.atan2(-dy).to_degrees().rem_euclid(360.0)
}
fn pt_seg_dist(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-9 {
        0.0
    } else {
        (((px - x1) * dx + (py - y1) * dy) / l2).clamp(0.0, 1.0)
    };
    (px - (x1 + t * dx)).hypot(py - (y1 + t * dy))
}

struct Ctx {
    bpos: Vec<Vec<[f64; 2]>>, // [bullet][t*7 + sub] -> (x, y)
    segs: Vec<[f64; 7]>,      // ax, ay, bx, by, t_from, t_to, weight
    pts: Vec<[f64; 4]>,       // x, y, radius, weight
    hard_r: f64,
    soft_r: f64,
    gx: f64,
    gy: f64,
    aim_ang: Option<f64>,
    aim_w: f64,
    r_t: f64,
}

struct Bot {
    round: u64,
    w: usize,
    h: usize,
    s: f64,
    u: f64,
    th: f64,
    walls: Vec<[f64; 4]>,
    open: Vec<u8>, // bit 1=N open, 2=E, 4=S, 8=W
    cache_goal: i32,
    dist: Vec<i32>,
    prev_fire: bool,
    prev_en: Vec<(usize, f64, f64)>,
    my_mines: Vec<(f64, f64)>,
    last_drop: i64,
    cd: u8, // ticks remaining where 'forward' is suppressed after firing (own bullet becomes lethal at age 2)
}

impl Bot {
    fn new() -> Self {
        Bot {
            round: u64::MAX,
            w: 0,
            h: 0,
            s: 1.0,
            u: 1.0,
            th: 1.0,
            walls: Vec::new(),
            open: Vec::new(),
            cache_goal: -2,
            dist: Vec::new(),
            prev_fire: false,
            prev_en: Vec::new(),
            my_mines: Vec::new(),
            last_drop: -1000,
            cd: 0,
        }
    }

    fn setup_maze(&mut self, m: &MazeObs, round: u64) {
        if self.round == round && !self.open.is_empty() {
            return;
        }
        self.round = round;
        self.w = m.width.max(1) as usize;
        self.h = m.height.max(1) as usize;
        self.s = m.scale.max(1.0);
        self.u = self.s / 50.0;
        self.th = m.wall_thickness.max(1.0);
        self.walls = m.walls.clone();
        let (w, h, s) = (self.w, self.h, self.s);
        let mut open = vec![0u8; w * h];
        for cy in 0..h {
            for cx in 0..w {
                let c = cy * w + cx;
                if cx + 1 < w {
                    open[c] |= 2;
                    open[c + 1] |= 8;
                }
                if cy + 1 < h {
                    open[c] |= 4;
                    open[c + w] |= 1;
                }
            }
        }
        for &[x1, y1, x2, y2] in &self.walls {
            if (y1 - y2).abs() < 1e-6 {
                let r = (y1 / s).round() as isize;
                let c0 = (x1.min(x2) / s).round() as isize;
                let c1 = (x1.max(x2) / s).round() as isize;
                if r >= 1 && r <= h as isize - 1 {
                    for c in c0..c1 {
                        if c >= 0 && c < w as isize {
                            open[(r - 1) as usize * w + c as usize] &= !4;
                            open[r as usize * w + c as usize] &= !1;
                        }
                    }
                }
            } else if (x1 - x2).abs() < 1e-6 {
                let c = (x1 / s).round() as isize;
                let r0 = (y1.min(y2) / s).round() as isize;
                let r1 = (y1.max(y2) / s).round() as isize;
                if c >= 1 && c <= w as isize - 1 {
                    for r in r0..r1 {
                        if r >= 0 && r < h as isize {
                            open[r as usize * w + (c - 1) as usize] &= !2;
                            open[r as usize * w + c as usize] &= !8;
                        }
                    }
                }
            }
        }
        self.open = open;
        self.cache_goal = -2;
    }

    fn cell(&self, x: f64, y: f64) -> usize {
        let cx = ((x / self.s).floor() as isize).clamp(0, self.w as isize - 1) as usize;
        let cy = ((y / self.s).floor() as isize).clamp(0, self.h as isize - 1) as usize;
        cy * self.w + cx
    }

    fn center(&self, c: usize) -> (f64, f64) {
        (((c % self.w) as f64 + 0.5) * self.s, ((c / self.w) as f64 + 0.5) * self.s)
    }

    fn bfs(&mut self, goal: usize) {
        if self.cache_goal == goal as i32 {
            return;
        }
        let (w, h) = (self.w, self.h);
        let mut d = vec![-1i32; w * h];
        d[goal] = 0;
        let mut q = VecDeque::new();
        q.push_back(goal);
        while let Some(c) = q.pop_front() {
            let (cx, cy) = (c % w, c / w);
            let m = self.open[c];
            let mut try_go = |n: usize, d: &mut Vec<i32>, q: &mut VecDeque<usize>| {
                if d[n] < 0 {
                    d[n] = d[c] + 1;
                    q.push_back(n);
                }
            };
            if m & 1 != 0 && cy > 0 {
                try_go(c - w, &mut d, &mut q);
            }
            if m & 2 != 0 && cx + 1 < w {
                try_go(c + 1, &mut d, &mut q);
            }
            if m & 4 != 0 && cy + 1 < h {
                try_go(c + w, &mut d, &mut q);
            }
            if m & 8 != 0 && cx > 0 {
                try_go(c - 1, &mut d, &mut q);
            }
        }
        self.dist = d;
        self.cache_goal = goal as i32;
    }

    /// Distance (px) of the shortest grid path from (x, y) to the goal cell, continuous inside a cell.
    fn potential(&self, x: f64, y: f64, gx: f64, gy: f64) -> f64 {
        let c = self.cell(x, y);
        let d = self.dist[c];
        if d < 0 {
            return 1e5;
        }
        if d == 0 {
            return (x - gx).hypot(y - gy);
        }
        let (cx, cy) = (c % self.w, c / self.w);
        let m = self.open[c];
        let mut best: Option<usize> = None;
        let cands = [
            (m & 1 != 0 && cy > 0, c - self.w),
            (m & 2 != 0 && cx + 1 < self.w, c + 1),
            (m & 4 != 0 && cy + 1 < self.h, c + self.w),
            (m & 8 != 0 && cx > 0, c - 1),
        ];
        for (ok, n) in cands {
            if ok && self.dist[n] == d - 1 {
                best = Some(n);
            }
        }
        match best {
            Some(n) => {
                let (nx, ny) = self.center(n);
                (d - 1) as f64 * self.s + (x - nx).hypot(y - ny)
            }
            None => d as f64 * self.s,
        }
    }

    fn blocked(&self, x: f64, y: f64, r: f64) -> bool {
        let lim = r + self.th * 0.5;
        self.walls.iter().any(|w| pt_seg_dist(x, y, w[0], w[1], w[2], w[3]) < lim)
    }

    fn is_perim(&self, w: &[f64; 4]) -> bool {
        let (wp, hp) = (self.w as f64 * self.s, self.h as f64 * self.s);
        (w[0] - w[2]).abs() < 1e-6 && (w[0].abs() < 1e-6 || (w[0] - wp).abs() < 1e-6)
            || (w[1] - w[3]).abs() < 1e-6 && (w[1].abs() < 1e-6 || (w[1] - hp).abs() < 1e-6)
    }

    /// Which velocity components must flip if a point at (x, y) touches a wall. (flip_x, flip_y)
    fn hit_wall(&self, x: f64, y: f64) -> (bool, bool) {
        let mut fx = false;
        let mut fy = false;
        for w in &self.walls {
            let extra = if self.is_perim(w) { self.th * 0.5 } else { 0.5 * self.u };
            if pt_seg_dist(x, y, w[0], w[1], w[2], w[3]) < self.th * 0.5 + extra {
                if (w[1] - w[3]).abs() < 1e-6 {
                    fy = true;
                } else {
                    fx = true;
                }
            }
        }
        (fx, fy)
    }

    /// Simulate a projectile for `ticks` ticks with 7 sub-steps each.
    fn sim_bullet(&self, x: f64, y: f64, vx: f64, vy: f64, ticks: usize) -> Vec<[f64; 2]> {
        let mut out = Vec::with_capacity(ticks * 7);
        let (mut x, mut y, mut vx, mut vy) = (x, y, vx, vy);
        for _ in 0..ticks {
            for _ in 0..7 {
                let mut nx = x + vx / 7.0;
                let mut ny = y + vy / 7.0;
                for _ in 0..2 {
                    let (fx, fy) = self.hit_wall(nx, ny);
                    if !fx && !fy {
                        break;
                    }
                    if fx {
                        vx = -vx;
                    }
                    if fy {
                        vy = -vy;
                    }
                    nx = x + vx / 7.0;
                    ny = y + vy / 7.0;
                }
                x = nx;
                y = ny;
                out.push([x, y]);
            }
        }
        out
    }

    fn los_clear(&self, ax: f64, ay: f64, bx: f64, by: f64, margin: f64) -> bool {
        let d = (bx - ax).hypot(by - ay);
        let n = (d / 2.0).ceil() as usize;
        let lim = self.th * 0.5 + margin;
        for i in 0..=n {
            let t = if n == 0 { 0.0 } else { i as f64 / n as f64 };
            let (px, py) = (ax + (bx - ax) * t, ay + (by - ay) * t);
            if self.walls.iter().any(|w| pt_seg_dist(px, py, w[0], w[1], w[2], w[3]) < lim) {
                return false;
            }
        }
        true
    }

    fn plan(&self, mx: f64, my: f64, mang: f64, ctx: &Ctx) -> Act {
        let (u, s) = (self.u, self.s);
        let mut cands: Vec<(Act, Act, usize)> = vec![
            (IDLE, IDLE, H),
            (Act { f: true, ..IDLE }, Act { f: true, ..IDLE }, H),
            (Act { b: true, ..IDLE }, Act { b: true, ..IDLE }, H),
            (Act { l: true, ..IDLE }, Act { l: true, ..IDLE }, H),
            (Act { r: true, ..IDLE }, Act { r: true, ..IDLE }, H),
            (Act { f: true, l: true, ..IDLE }, Act { f: true, l: true, ..IDLE }, H),
            (Act { f: true, r: true, ..IDLE }, Act { f: true, r: true, ..IDLE }, H),
            (Act { b: true, l: true, ..IDLE }, Act { b: true, l: true, ..IDLE }, H),
            (Act { b: true, r: true, ..IDLE }, Act { b: true, r: true, ..IDLE }, H),
        ];
        for k in [2usize, 4, 6] {
            cands.push((Act { l: true, ..IDLE }, Act { f: true, ..IDLE }, k));
            cands.push((Act { r: true, ..IDLE }, Act { f: true, ..IDLE }, k));
            cands.push((Act { l: true, ..IDLE }, Act { b: true, ..IDLE }, k));
            cands.push((Act { r: true, ..IDLE }, Act { b: true, ..IDLE }, k));
        }
        let mut best = (f64::INFINITY, IDLE);
        for (a0, a1, k) in cands {
            let mut x = mx;
            let mut y = my;
            let mut ang = mang;
            let mut danger = 0.0f64;
            for t in 0..H {
                let a = if t < k { a0 } else { a1 };
                if t == 0 {
                    ang = (ang / 10.0).round() * 10.0;
                }
                if a.r {
                    ang += 10.0;
                }
                if a.l {
                    ang -= 10.0;
                }
                ang = ang.rem_euclid(360.0);
                let sp = (if a.f { 4.0 } else { 0.0 } + if a.b { -2.5 } else { 0.0 }) * u;
                if sp != 0.0 {
                    let (dx, dy) = dir_of(ang);
                    for _ in 0..3 {
                        let nx = x + dx * sp / 3.0;
                        let ny = y + dy * sp / 3.0;
                        if self.blocked(nx, ny, ctx.r_t) {
                            break;
                        }
                        x = nx;
                        y = ny;
                    }
                }
                let w = 1.0 + 3.0 / (1.0 + t as f64);
                for bp in &ctx.bpos {
                    for q in &bp[t * 7..t * 7 + 7] {
                        let d = (q[0] - x).hypot(q[1] - y);
                        if d < ctx.hard_r {
                            danger += 12.0 * w;
                            break;
                        } else if d < ctx.soft_r {
                            danger += 0.12;
                        }
                    }
                }
                for g in &ctx.segs {
                    if t as f64 >= g[4] && t as f64 <= g[5] && pt_seg_dist(x, y, g[0], g[1], g[2], g[3]) < ctx.hard_r {
                        danger += g[6] * w;
                    }
                }
                for p in &ctx.pts {
                    if (p[0] - x).hypot(p[1] - y) < p[2] {
                        danger += p[3] * w;
                    }
                }
            }
            let mut tac = self.potential(x, y, ctx.gx, ctx.gy);
            if let Some(aa) = ctx.aim_ang {
                tac -= ctx.aim_w * (1.0 - ang_diff(ang, aa).abs() / 180.0);
            }
            let score = danger + tac / s;
            if score < best.0 {
                best = (score, a0);
            }
        }
        best.1
    }

    fn decide(&mut self, o: &TickObservation) -> BotAction {
        if o.msg_type != "tick" {
            return BotAction::default();
        }
        if self.round != o.round {
            self.prev_fire = false;
            self.prev_en.clear();
            self.my_mines.clear();
            self.last_drop = -1000;
            self.cd = 0;
        }
        self.setup_maze(&o.maze, o.round);
        let me = &o.me;
        if !me.alive {
            self.prev_fire = false;
            self.prev_en = o.tanks.iter().map(|t| (t.id, t.x, t.y)).collect();
            return BotAction::default();
        }
        let (s, u, ts) = (self.s, self.u, me.tank_scale);
        let (mx, my, mang) = (me.x, me.y, me.angle);
        let playing = o.phase == "playing";
        let is_enemy = |t: &TankObs| t.alive && t.id != me.id && (me.team.is_none() || t.team != me.team);
        let enemies: Vec<&TankObs> = o.tanks.iter().filter(|t| is_enemy(t)).collect();
        // enemy velocities (px/tick)
        let mut vels: Vec<(usize, f64, f64)> = Vec::new();
        for e in &enemies {
            let mut v = (0.0, 0.0);
            if let Some(p) = self.prev_en.iter().find(|p| p.0 == e.id) {
                v = (e.x - p.1, e.y - p.2);
            }
            v = (v.0.clamp(-5.0 * u, 5.0 * u), v.1.clamp(-5.0 * u, 5.0 * u));
            vels.push((e.id, v.0, v.1));
        }
        self.prev_en = o.tanks.iter().map(|t| (t.id, t.x, t.y)).collect();

        // primary enemy: nearest by BFS steps
        let myc = self.cell(mx, my);
        let mut enemy: Option<&TankObs> = None;
        if !enemies.is_empty() {
            let mut bestd = i32::MAX;
            for e in &enemies {
                self.bfs(self.cell(e.x, e.y));
                let d = self.dist[myc];
                let d = if d < 0 { 1000 } else { d };
                if d < bestd {
                    bestd = d;
                    enemy = Some(e);
                }
            }
        }
        let (ex, ey) = enemy.map(|e| (e.x, e.y)).unwrap_or((mx, my));
        let (evx, evy) = enemy
            .and_then(|e| vels.iter().find(|v| v.0 == e.id))
            .map(|v| (v.1, v.2))
            .unwrap_or((0.0, 0.0));
        let dist_e = (ex - mx).hypot(ey - my);
        let ang_e = vec_to_angle(ex - mx, ey - my);

        // ---- threat model ----
        let shield = match me.equipment.as_ref() {
            Some(TankEquipmentObs::Shield { impacts_left, .. }) => *impacts_left > 0,
            _ => false,
        };
        let mut ctx = Ctx {
            bpos: Vec::new(),
            segs: Vec::new(),
            pts: Vec::new(),
            hard_r: 55.0 * ts + 1.5 * u,
            soft_r: 75.0 * ts + 2.5 * u,
            gx: ex,
            gy: ey,
            aim_ang: None,
            aim_w: 0.0,
            r_t: 38.0 * ts,
        };
        for b in &o.bullets {
            if b.owner == me.id && (b.x - mx).hypot(b.y - my) < 0.35 * s {
                continue; // just fired by me, moving away
            }
            ctx.bpos.push(self.sim_bullet(b.x, b.y, b.vx, b.vy, H));
        }
        for p in &o.projectiles {
            if p.owner == me.id && (p.x - mx).hypot(p.y - my) < 0.35 * s && p.kind != "remote" && p.kind != "homing" {
                continue;
            }
            ctx.bpos.push(self.sim_bullet(p.x, p.y, p.vx, p.vy, H));
        }
        if shield && !o.brawl_shield {
            ctx.hard_r *= 0.55;
        }
        // enemy laser sight lines and active lasers
        for a in o.aimers.iter().chain(o.lasers.iter()) {
            if a.owner == me.id && o.lasers.iter().all(|l| l.owner != me.id) {
                continue;
            }
            for seg in a.points.windows(2) {
                ctx.segs.push([seg[0][0], seg[0][1], seg[1][0], seg[1][1], 0.0, H as f64, 12.0]);
            }
        }
        for d in &o.death_rays {
            if d.owner == me.id {
                continue;
            }
            let (f, t) = if d.phase == "charging" { ((15 - d.tick as i64).max(0) as f64, H as f64) } else { (0.0, (30 - d.tick as i64).max(0) as f64) };
            ctx.segs.push([d.origin[0], d.origin[1], d.end[0], d.end[1], f, t, 12.0]);
        }
        // mines
        for m in &o.mines {
            if m.armed || m.countdown {
                ctx.pts.push([m.x, m.y, 1.55 * s, 12.0]);
            } else {
                ctx.pts.push([m.x, m.y, m.trigger_radius + 40.0 * ts + 0.25 * s, 5.0]);
            }
        }
        for m in &self.my_mines {
            let visible = o.mines.iter().any(|v| (v.x - m.0).hypot(v.y - m.1) < 0.3 * s);
            if !visible {
                ctx.pts.push([m.0, m.1, 0.5 * s, 2.5]);
            }
        }
        let threat_soon = |n: usize, hard_r: f64| -> bool {
            ctx.bpos.iter().any(|bp| {
                (0..n).any(|t| bp[t * 7..t * 7 + 7].iter().any(|q| (q[0] - mx).hypot(q[1] - my) < hard_r * 1.25))
            })
        };

        // ---- goal & tactical weights ----
        let weapon = me.weapon.as_str();
        let has_toro = matches!(me.equipment.as_ref(), Some(TankEquipmentObs::ElToro { .. }));
        let mut goal = (ex, ey);
        let mut goal_cell = self.cell(ex, ey);
        if weapon == "bullet" && !shield && enemy.is_some() {
            let mut bestc: Option<(i32, f64, f64)> = None;
            for c in o.crates.iter().filter(|c| c.landed) {
                let cc = self.cell(c.x, c.y);
                self.bfs(cc);
                let d = self.dist[myc];
                if d < 0 {
                    continue;
                }
                if bestc.is_none() || d < bestc.unwrap().0 {
                    bestc = Some((d, c.x, c.y));
                }
            }
            if let Some((dc, cx, cy)) = bestc {
                self.bfs(self.cell(ex, ey));
                let de = self.dist[myc].max(0);
                if dc <= de + 3 {
                    goal = (cx, cy);
                    goal_cell = self.cell(cx, cy);
                }
            }
        }
        self.bfs(goal_cell);
        ctx.gx = goal.0;
        ctx.gy = goal.1;
        if enemy.is_some() && (weapon == "death_ray" || self.los_clear(mx, my, ex, ey, 0.6 * u)) {
            ctx.aim_ang = Some(ang_e);
            ctx.aim_w = 0.45 * s;
        }
        if weapon == "mine" {
            ctx.pts.push([ex, ey, 1.3 * s, 2.0]);
        }
        // enemy lines of fire: an enemy that sees me and faces me is about to shoot
        for e in &enemies {
            let de = (e.x - mx).hypot(e.y - my);
            if de < 3.0 * s && de > 0.2 * s {
                let a = vec_to_angle(mx - e.x, my - e.y);
                if ang_diff(e.angle, a).abs() < 20.0 && false && self.los_clear(e.x, e.y, mx, my, 0.6 * u) {
                    let (dx, dy) = ((mx - e.x) / de, (my - e.y) / de);
                    ctx.segs.push([e.x, e.y, mx + dx * 0.6 * s, my + dy * 0.6 * s, 0.0, H as f64, 4.0]);
                }
            }
        }
        if enemy.is_none() {
            ctx.aim_ang = None;
        }

        // ---- remote missile steering override ----
        if let Some(rc) = &me.my_rc_missile {
            let close = (rc.x - mx).hypot(rc.y - my) < 0.8 * s;
            if threat_soon(8, ctx.hard_r) || close {
                let fire = !self.prev_fire;
                self.prev_fire = fire;
                return BotAction { fire, thought: Some("紧急取消遥控".into()), ..BotAction::default() };
            }
            self.prev_fire = false;
            if let Some(e) = enemy {
                let mc = self.cell(rc.x, rc.y);
                let ec = self.cell(e.x, e.y);
                let mut tx = e.x;
                let mut ty = e.y;
                if mc != ec {
                    self.bfs(ec);
                    let mut c = mc;
                    for _ in 0..4 {
                        let (cx, cy) = (c % self.w, c / self.w);
                        let m = self.open[c];
                        let d = self.dist[c];
                        let mut next = None;
                        for (ok, n) in [(m & 1 != 0 && cy > 0, c - self.w), (m & 2 != 0 && cx + 1 < self.w, c + 1), (m & 4 != 0 && cy + 1 < self.h, c + self.w), (m & 8 != 0 && cx > 0, c - 1)] {
                            if ok && self.dist[n] == d - 1 {
                                next = Some(n);
                            }
                        }
                        match next {
                            Some(n) if self.dist[n] > 0 => c = n,
                            Some(n) => {
                                let (a, b) = self.center(n);
                                tx = a;
                                ty = b;
                                break;
                            }
                            None => break,
                        }
                    }
                }
                let diff = ang_diff(rc.angle, vec_to_angle(tx - rc.x, ty - rc.y));
                return BotAction { left: diff < -4.0, right: diff > 4.0, thought: Some("遥控穿迷宫".into()), ..BotAction::default() };
            }
            return BotAction::default();
        }

        let mut act = self.plan(mx, my, mang, &ctx);
        if self.cd > 0 {
            self.cd -= 1;
            act.f = false;
        }
        if me.gatling.active || me.gatling.spinning {
            act.f = false;
        }

        // ---- fire decision ----
        let mut fire = false;
        let mut pulse = |want: bool, bot: &mut Bot| -> bool {
            let f = want && !bot.prev_fire;
            bot.prev_fire = f;
            f
        };
        let mut thought = "";
        let mut fired = false;
        if playing && enemy.is_some() {
            let e = enemy.unwrap();
            let err = ang_diff(mang, ang_e);
            let los = self.los_clear(mx, my, ex, ey, 0.6 * u);
            let muzzle = (mx + dir_of(mang).0 * 0.28125 * s, my + dir_of(mang).1 * 0.28125 * s);
            let (mdx, mdy) = dir_of(mang);
            let path09 = self.los_clear(muzzle.0, muzzle.1, mx + mdx * 0.9 * s, my + mdy * 0.9 * s, 0.4 * u);
            let path10 = self.los_clear(muzzle.0, muzzle.1, mx + mdx * 1.0 * s, my + mdy * 1.0 * s, 0.4 * u);
            let path178 = self.los_clear(muzzle.0, muzzle.1, mx + mdx * 1.78 * s, my + mdy * 1.78 * s, 0.4 * u);
            if me.gatling.active || me.gatling.spinning {
                fire = true;
                self.prev_fire = true;
                thought = "加特林连射";
            } else if has_toro {
                if err.abs() < 12.0 && dist_e < 3.5 * s && los && path178 && o.tick as i64 - self.last_drop > 20 {
                    fire = pulse(true, self);
                    self.last_drop = o.tick as i64;
                    thought = "蛮牛冲锋";
                }
            } else {
                match weapon {
                    "laser" => {
                        let mut hit = false;
                        if let Some(pts) = &me.my_aimer {
                            for e2 in &enemies {
                                for seg in pts.windows(2) {
                                    if pt_seg_dist(e2.x, e2.y, seg[0][0], seg[0][1], seg[1][0], seg[1][1]) < 45.0 * ts {
                                        hit = true;
                                    }
                                }
                            }
                        }
                        if hit {
                            fire = pulse(true, self);
                            thought = "激光命中线";
                        }
                    }
                    "frag" => {
                        if let Some(f) = &me.my_frag {
                            let de = (f.x - e.x).hypot(f.y - e.y);
                            let dm = (f.x - mx).hypot(f.y - my);
                            if f.can_detonate && de < 1.3 * s && dm > 1.8 * s {
                                fire = pulse(true, self);
                                thought = "破片引爆";
                            }
                        } else if err.abs() < 10.0 && path10 {
                            fire = pulse(true, self);
                            thought = "发射破片";
                        }
                    }
                    "gatling" => {
                        if los && err.abs() < 20.0 {
                            fire = pulse(true, self);
                            self.prev_fire = true;
                            thought = "加特林启动";
                        }
                    }
                    "homing" | "remote" => {
                        let mine_count = o.projectiles.iter().filter(|p| p.owner == me.id && p.kind == weapon).count();
                        let tol = if weapon == "homing" { 30.0 } else { 40.0 };
                        if mine_count == 0 && err.abs() < tol && path09 && dist_e > 1.2 * s {
                            fire = pulse(true, self);
                            thought = "发射导弹";
                        }
                    }
                    "death_ray" => {
                        if me.my_death_ray.is_none() && err.abs() < 6.0 && !threat_soon(15, ctx.hard_r) {
                            fire = pulse(true, self);
                            thought = "死光穿墙";
                        }
                    }
                    "mine" => {
                        if me.mines_left > 0 && o.tick as i64 - self.last_drop > 30 && dist_e < 4.5 * s && (act.f || act.b) {
                            fire = pulse(true, self);
                            self.last_drop = o.tick as i64;
                            let (dx, dy) = dir_of(mang);
                            self.my_mines.push((mx - dx * 0.4 * s, my - dy * 0.4 * s));
                            thought = "布雷";
                        }
                    }
                    _ => {
                        // standard bullet: lead the target, need LOS, avoid self-bounce kills
                        let bs = 4.5 * u;
                        let mut tx = ex;
                        let mut ty = ey;
                        for _ in 0..3 {
                            let d = (tx - mx).hypot(ty - my);
                            tx = ex + evx * d / bs;
                            ty = ey + evy * d / bs;
                        }
                        let want_ang = vec_to_angle(tx - mx, ty - my);
                        let err2 = ang_diff(mang, want_ang);
                        let mut safe = true;
                        if dist_e > 1.1 * s {
                            let path = self.sim_bullet(muzzle.0, muzzle.1, dir_of(mang).0 * bs, dir_of(mang).1 * bs, 45);
                            if path.iter().skip(14).any(|q| (q[0] - mx).hypot(q[1] - my) < 55.0 * ts + 1.5 * u) {
                                safe = false;
                            }
                        }
                        if err2.abs() < 9.0 && me.live_bullets < me.max_bullets && safe && self.los_clear(muzzle.0, muzzle.1, tx, ty, 0.5 * u) {
                            fire = pulse(true, self);
                            thought = "直瞄射击";
                        }
                    }
                }
            }
        }
        if fire && !has_toro && weapon != "mine" && !me.gatling.active && !me.gatling.spinning {
            fired = true;
        }
        if fired && self.cd == 0 {
            self.cd = 2;
        }
        if !fire && !me.gatling.active && !me.gatling.spinning {
            self.prev_fire = false;
        }
        if thought.is_empty() {
            thought = if ctx.bpos.is_empty() { "巡航" } else { "避弹" };
        }
        BotAction {
            forward: act.f,
            backward: act.b,
            left: act.l,
            right: act.r,
            fire,
            thought: Some(thought.into()),
        }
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
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.contains("\"type\":\"end\"") || t.contains("\"type\": \"end\"") {
            break;
        }
        let action = match serde_json::from_str::<TickObservation>(t) {
            Ok(obs) => bot.decide(&obs),
            Err(_) => BotAction::default(),
        };
        if serde_json::to_writer(&mut writer, &action).is_err() || writer.write_all(b"\n").is_err() || writer.flush().is_err() {
            break;
        }
    }
}
