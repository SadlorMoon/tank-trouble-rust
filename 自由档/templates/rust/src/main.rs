//! High-performance Pure-4399 v4.0 Rust Bot Starter (JSON-Lines SDK v1).
//!
//! Build release binary:
//!   cd templates/rust && cargo build --release
//!
//! Run against Laika:
//!   ./bin/tank_arena.exe --bot "cmd:templates/rust/target/release/my_4399_bot.exe" --bot laika --rounds 5
//!   python tools/eval_4399_bot.py --bot "cmd:templates/rust/target/release/my_4399_bot.exe" --seeds 4

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::io::{self, BufRead, BufWriter, Write};

mod protocol;

use protocol::{BotAction, MazeObs, TankObs, TickObservation};

#[derive(Default)]
struct MazeGrid {
    key: (u64, u32, u32),
    width: usize,
    height: usize,
    scale: f64,
    /// Open edges per cell index (y * width + x): bit 0=N, 1=E, 2=S, 3=W.
    open: Vec<u8>,
}

impl MazeGrid {
    fn sync(&mut self, round: u64, maze: &MazeObs) {
        let key = (round, maze.width, maze.height);
        if self.key == key && !self.open.is_empty() {
            return;
        }
        self.key = key;
        self.width = maze.width.max(1) as usize;
        self.height = maze.height.max(1) as usize;
        self.scale = maze.scale.max(1.0);
        let w = self.width;
        let h = self.height;
        self.open.clear();
        self.open.resize(w * h, 0b1111);

        // Close outer perimeter
        for x in 0..w {
            self.open[x] &= !1; // North
            self.open[(h - 1) * w + x] &= !4; // South
        }
        for y in 0..h {
            self.open[y * w] &= !8; // West
            self.open[y * w + (w - 1)] &= !2; // East
        }

        let s = self.scale;
        let eps = 0.05 * s;
        for &[x1, y1, x2, y2] in &maze.walls {
            if (y1 - y2).abs() < eps {
                // Horizontal wall at row boundary r
                let r = (y1 / s).round() as isize;
                let c0 = (x1.min(x2) / s).round() as isize;
                let c1 = (x1.max(x2) / s).round() as isize;
                for c in c0..c1 {
                    if c >= 0 && (c as usize) < w {
                        let cx = c as usize;
                        if r > 0 && (r as usize) <= h {
                            self.open[(r as usize - 1) * w + cx] &= !4; // South of upper cell
                        }
                        if r >= 0 && (r as usize) < h {
                            self.open[(r as usize) * w + cx] &= !1; // North of lower cell
                        }
                    }
                }
            } else if (x1 - x2).abs() < eps {
                // Vertical wall at col boundary c
                let c = (x1 / s).round() as isize;
                let r0 = (y1.min(y2) / s).round() as isize;
                let r1 = (y1.max(y2) / s).round() as isize;
                for r in r0..r1 {
                    if r >= 0 && (r as usize) < h {
                        let ry = r as usize;
                        if c > 0 && (c as usize) <= w {
                            self.open[ry * w + (c as usize - 1)] &= !2; // East of left cell
                        }
                        if c >= 0 && (c as usize) < w {
                            self.open[ry * w + (c as usize)] &= !8; // West of right cell
                        }
                    }
                }
            }
        }
    }

    fn cell_of(&self, x: f64, y: f64) -> (usize, usize) {
        let cx = ((x / self.scale).floor() as isize).clamp(0, self.width as isize - 1) as usize;
        let cy = ((y / self.scale).floor() as isize).clamp(0, self.height as isize - 1) as usize;
        (cx, cy)
    }

    fn cell_center(&self, cx: usize, cy: usize) -> (f64, f64) {
        ((cx as f64 + 0.5) * self.scale, (cy as f64 + 0.5) * self.scale)
    }

    /// Shortest-path next waypoint from `src` to `dst` using BFS.
    fn next_waypoint(&self, sx: f64, sy: f64, tx: f64, ty: f64) -> (f64, f64) {
        let (scx, scy) = self.cell_of(sx, sy);
        let (tcx, tcy) = self.cell_of(tx, ty);
        if scx == tcx && scy == tcy {
            return (tx, ty);
        }
        let w = self.width;
        let n = w * self.height;
        let start = scy * w + scx;
        let goal = tcy * w + tcx;

        let mut parent = vec![usize::MAX; n];
        let mut queue = VecDeque::with_capacity(n);
        parent[start] = start;
        queue.push_back(start);

        while let Some(cur) = queue.pop_front() {
            if cur == goal {
                break;
            }
            let cx = cur % w;
            let cy = cur / w;
            let mask = self.open[cur];
            let neighbors = [
                (mask & 1 != 0 && cy > 0).then(|| (cy - 1) * w + cx),
                (mask & 2 != 0 && cx + 1 < w).then(|| cy * w + cx + 1),
                (mask & 4 != 0 && cy + 1 < self.height).then(|| (cy + 1) * w + cx),
                (mask & 8 != 0 && cx > 0).then(|| cy * w + cx - 1),
            ];
            for nb in neighbors.into_iter().flatten() {
                if parent[nb] == usize::MAX {
                    parent[nb] = cur;
                    queue.push_back(nb);
                }
            }
        }

        if parent[goal] == usize::MAX {
            return (tx, ty);
        }
        let mut step = goal;
        while parent[step] != start && parent[step] != step {
            step = parent[step];
        }
        self.cell_center(step % w, step / w)
    }
}

fn vec_to_angle(dx: f64, dy: f64) -> f64 {
    dx.atan2(-dy).to_degrees().rem_euclid(360.0)
}

fn angle_diff(current_deg: f64, target_deg: f64) -> f64 {
    (target_deg - current_deg + 180.0).rem_euclid(360.0) - 180.0
}

fn dist_point_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-9 {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len_sq).clamp(0.0, 1.0);
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

#[allow(clippy::too_many_arguments)]
fn seg_intersects(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, dx: f64, dy: f64) -> bool {
    let rx = bx - ax;
    let ry = by - ay;
    let sx = dx - cx;
    let sy = dy - cy;
    let denom = rx * sy - ry * sx;
    if denom.abs() <= 1e-9 {
        return false;
    }
    let qpx = cx - ax;
    let qpy = cy - ay;
    let t = (qpx * sy - qpy * sx) / denom;
    let u = (qpx * ry - qpy * rx) / denom;
    (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
}

fn has_clear_los(ax: f64, ay: f64, bx: f64, by: f64, walls: &[[f64; 4]]) -> bool {
    for &[wx1, wy1, wx2, wy2] in walls {
        if seg_intersects(ax, ay, bx, by, wx1, wy1, wx2, wy2) {
            return false;
        }
    }
    true
}

struct StarterRustBot {
    grid: MazeGrid,
    prev_fire: bool,
}

impl StarterRustBot {
    fn new() -> Self {
        Self {
            grid: MazeGrid::default(),
            prev_fire: false,
        }
    }

    fn decide(&mut self, obs: &TickObservation) -> BotAction {
        let me = &obs.me;
        if !me.alive || obs.phase != "playing" {
            self.prev_fire = false;
            return BotAction::default();
        }

        self.grid.sync(obs.round, &obs.maze);
        let scale = obs.maze.scale.max(1.0);
        let tank_r = 55.0 * me.tank_scale;

        let enemy: Option<&TankObs> = obs
            .tanks
            .iter()
            .filter(|t| {
                t.alive
                    && t.id != me.id
                    && (me.team.is_none() || t.team != me.team)
            })
            .min_by(|a, b| {
                let da = (a.x - me.x).hypot(a.y - me.y);
                let db = (b.x - me.x).hypot(b.y - me.y);
                da.total_cmp(&db)
            });

        let Some(enemy) = enemy else {
            self.prev_fire = false;
            return BotAction::default();
        };

        if let Some(rc) = &me.my_rc_missile {
            let (wx, wy) = self.grid.next_waypoint(rc.x, rc.y, enemy.x, enemy.y);
            let diff = angle_diff(rc.angle, vec_to_angle(wx - rc.x, wy - rc.y));
            self.prev_fire = false;
            return BotAction {
                left: diff < -6.0,
                right: diff > 6.0,
                thought: Some("RC追踪".to_string()),
                ..BotAction::default()
            };
        }

        if let Some(frag) = &me.my_frag {
            if frag.can_detonate {
                let d_enemy = (frag.x - enemy.x).hypot(frag.y - enemy.y);
                let d_me = (frag.x - me.x).hypot(frag.y - me.y);
                if d_enemy < 1.35 * scale
                    && d_me > 0.9 * scale
                    && has_clear_los(frag.x, frag.y, enemy.x, enemy.y, &obs.maze.walls)
                {
                    let fire = !self.prev_fire;
                    self.prev_fire = fire;
                    return BotAction {
                        fire,
                        thought: Some("破片引爆".to_string()),
                        ..BotAction::default()
                    };
                }
            }
        }

        let mut target = (enemy.x, enemy.y);
        if me.weapon == "bullet" {
            if let Some(cr) = obs
                .crates
                .iter()
                .filter(|c| c.landed)
                .min_by(|a, b| {
                    (a.x - me.x)
                        .hypot(a.y - me.y)
                        .total_cmp(&(b.x - me.x).hypot(b.y - me.y))
                })
            {
                let d_crate = (cr.x - me.x).hypot(cr.y - me.y);
                let d_enemy = (enemy.x - me.x).hypot(enemy.y - me.y);
                if d_crate < d_enemy * 0.9 {
                    target = (cr.x, cr.y);
                }
            }
        }

        let (wx, wy) = self.grid.next_waypoint(me.x, me.y, target.0, target.1);
        let aim_dx = enemy.x - me.x;
        let aim_dy = enemy.y - me.y;
        let dist_enemy = aim_dx.hypot(aim_dy);
        let enemy_ang = vec_to_angle(aim_dx, aim_dy);
        let enemy_diff = angle_diff(me.angle, enemy_ang);
        let clear_los = has_clear_los(me.x, me.y, enemy.x, enemy.y, &obs.maze.walls);

        let mut want_fire = false;
        let mut hold_fire = false;
        let mut steer_angle = vec_to_angle(wx - me.x, wy - me.y);
        let mut move_forward = true;

        match me.weapon.as_str() {
            "death_ray" => {
                steer_angle = enemy_ang;
                move_forward = false;
                if enemy_diff.abs() < 6.5 {
                    want_fire = true;
                }
            }
            "laser" => {
                if let Some(pts) = &me.my_aimer {
                    for seg in pts.windows(2) {
                        if dist_point_to_segment(
                            enemy.x, enemy.y, seg[0][0], seg[0][1], seg[1][0], seg[1][1],
                        ) < tank_r * 1.15
                        {
                            want_fire = true;
                            break;
                        }
                    }
                }
                if clear_los {
                    steer_angle = enemy_ang;
                }
            }
            "gatling" => {
                if me.gatling.active || (clear_los && enemy_diff.abs() < 16.0) {
                    steer_angle = enemy_ang;
                    hold_fire = true;
                    want_fire = true;
                }
            }
            _ => {
                if clear_los && enemy_diff.abs() < 9.5 && dist_enemy > 0.65 * scale {
                    steer_angle = enemy_ang;
                    if me.live_bullets < me.max_bullets {
                        want_fire = true;
                    }
                }
            }
        }

        let nav_diff = angle_diff(me.angle, steer_angle);
        let left = nav_diff < -5.0;
        let right = nav_diff > 5.0;
        let forward = move_forward && nav_diff.abs() < 70.0;
        let backward = move_forward && nav_diff.abs() > 145.0;

        let fire = if hold_fire {
            want_fire
        } else {
            want_fire && !self.prev_fire
        };
        self.prev_fire = fire;

        BotAction {
            round: None,
            tick: None,
            forward,
            backward,
            left,
            right,
            fire,
            thought: Some(if fire { "Rust开火" } else { "Rust巡航" }.to_string()),
            say: None,
        }
    }
}

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut line = String::with_capacity(8192);
    let mut bot = StarterRustBot::new();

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
        // Quick check for end message
        if trimmed.contains("\"type\":\"end\"") || trimmed.contains("\"type\": \"end\"") {
            break;
        }
        let action = match serde_json::from_str::<TickObservation>(trimmed) {
            Ok(obs) => {
                let mut act = bot.decide(&obs);
                act.round = Some(obs.round);
                act.tick = Some(obs.tick);
                act
            }
            Err(_) => BotAction::default(),
        };
        if serde_json::to_writer(&mut writer, &action).is_err() {
            break;
        }
        if writer.write_all(b"\n").is_err() || writer.flush().is_err() {
            break;
        }
    }
}
