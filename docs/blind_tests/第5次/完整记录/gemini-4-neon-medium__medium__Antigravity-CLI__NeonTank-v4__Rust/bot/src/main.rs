// NeonTank v1.0 - Zero-dependency Rust Bot for Tank Trouble Pure-4399 v4.0 SDK v1
// Build: rustc --edition 2021 -O mybot/src/main.rs -o mybot/neon_tank.exe

use std::collections::VecDeque;
use std::io::{self, BufRead, BufWriter, Write};

// ==================== Minimal Zero-Dep JSON Parser ====================

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    #[inline]
    fn get(&self, key: &str) -> Option<&JsonVal> {
        if let JsonVal::Obj(pairs) = self {
            for (k, v) in pairs {
                if k == key {
                    return Some(v);
                }
            }
        }
        None
    }
    #[inline]
    fn as_f64(&self) -> Option<f64> {
        if let JsonVal::Num(n) = self { Some(*n) } else { None }
    }
    #[inline]
    fn as_u64(&self) -> Option<u64> {
        self.as_f64().map(|n| n.max(0.0) as u64)
    }
    #[inline]
    fn as_usize(&self) -> Option<usize> {
        self.as_f64().map(|n| n.max(0.0) as usize)
    }
    #[inline]
    fn as_bool(&self) -> Option<bool> {
        if let JsonVal::Bool(b) = self { Some(*b) } else { None }
    }
    #[inline]
    fn as_str(&self) -> Option<&str> {
        if let JsonVal::Str(s) = self { Some(s.as_str()) } else { None }
    }
    #[inline]
    fn as_arr(&self) -> Option<&[JsonVal]> {
        if let JsonVal::Arr(a) = self { Some(a.as_slice()) } else { None }
    }
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self { b: s.as_bytes(), i: 0 }
    }
    #[inline]
    fn skip_ws(&mut self) {
        while self.i < self.b.len() {
            match self.b[self.i] {
                b' ' | b'\t' | b'\r' | b'\n' => self.i += 1,
                _ => break,
            }
        }
    }
    fn parse_val(&mut self) -> Option<JsonVal> {
        self.skip_ws();
        if self.i >= self.b.len() {
            return None;
        }
        match self.b[self.i] {
            b'n' => {
                if self.b[self.i..].starts_with(b"null") {
                    self.i += 4;
                    Some(JsonVal::Null)
                } else {
                    None
                }
            }
            b't' => {
                if self.b[self.i..].starts_with(b"true") {
                    self.i += 4;
                    Some(JsonVal::Bool(true))
                } else {
                    None
                }
            }
            b'f' => {
                if self.b[self.i..].starts_with(b"false") {
                    self.i += 5;
                    Some(JsonVal::Bool(false))
                } else {
                    None
                }
            }
            b'"' => self.parse_str().map(JsonVal::Str),
            b'[' => self.parse_arr(),
            b'{' => self.parse_obj(),
            b'-' | b'0'..=b'9' => self.parse_num(),
            _ => None,
        }
    }
    fn parse_str(&mut self) -> Option<String> {
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let start = self.i;
        let mut has_escape = false;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if c == b'"' {
                let s = if !has_escape {
                    std::str::from_utf8(&self.b[start..self.i]).ok()?.to_string()
                } else {
                    self.unescape(&self.b[start..self.i])?
                };
                self.i += 1;
                return Some(s);
            }
            if c == b'\\' {
                has_escape = true;
                self.i += 2;
            } else {
                self.i += 1;
            }
        }
        None
    }
    fn unescape(&self, bytes: &[u8]) -> Option<String> {
        let mut out = String::with_capacity(bytes.len());
        let mut j = 0;
        while j < bytes.len() {
            if bytes[j] == b'\\' && j + 1 < bytes.len() {
                j += 1;
                match bytes[j] {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' if j + 4 < bytes.len() => {
                        let hex = std::str::from_utf8(&bytes[j + 1..j + 5]).ok()?;
                        if let Ok(code) = u32::from_str_radix(hex, 16) {
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        j += 4;
                    }
                    other => out.push(other as char),
                }
                j += 1;
            } else {
                let start = j;
                while j < bytes.len() && bytes[j] != b'\\' {
                    j += 1;
                }
                out.push_str(std::str::from_utf8(&bytes[start..j]).ok()?);
            }
        }
        Some(out)
    }
    fn parse_num(&mut self) -> Option<JsonVal> {
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        while self.i < self.b.len() {
            match self.b[self.i] {
                b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-' => self.i += 1,
                _ => break,
            }
        }
        let s = std::str::from_utf8(&self.b[start..self.i]).ok()?;
        s.parse::<f64>().ok().map(JsonVal::Num)
    }
    fn parse_arr(&mut self) -> Option<JsonVal> {
        self.i += 1;
        let mut arr = Vec::new();
        self.skip_ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Some(JsonVal::Arr(arr));
        }
        loop {
            arr.push(self.parse_val()?);
            self.skip_ws();
            match self.b.get(self.i) {
                Some(&b',') => self.i += 1,
                Some(&b']') => {
                    self.i += 1;
                    return Some(JsonVal::Arr(arr));
                }
                _ => return None,
            }
        }
    }
    fn parse_obj(&mut self) -> Option<JsonVal> {
        self.i += 1;
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Some(JsonVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.b.get(self.i) != Some(&b':') {
                return None;
            }
            self.i += 1;
            let v = self.parse_val()?;
            pairs.push((k, v));
            self.skip_ws();
            match self.b.get(self.i) {
                Some(&b',') => self.i += 1,
                Some(&b'}') => {
                    self.i += 1;
                    return Some(JsonVal::Obj(pairs));
                }
                _ => return None,
            }
        }
    }
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// ==================== Parsed Data Structures ====================

#[derive(Clone, Debug)]
struct WallBox {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
struct TankInfo {
    id: usize,
    team: Option<u64>,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    angle: f64,
    alive: bool,
    weapon: String,
    control_locked: bool,
    shield_radius: f64,
    shield_impacts_left: usize,
    el_toro_phase: Option<String>,
    el_toro_ticks: u32,
}

#[derive(Clone, Debug)]
struct BulletInfo {
    owner: usize,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    ticks_left: u32,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
struct ProjInfo {
    kind: String,
    owner: usize,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    angle: f64,
    ticks_left: Option<u32>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
struct CrateInfo {
    x: f64,
    y: f64,
    weapon: Option<String>,
    equip: Option<String>,
    landed: bool,
}

#[derive(Clone, Debug)]
struct MineInfo {
    owner: usize,
    x: f64,
    y: f64,
    trigger_radius: f64,
    deadly_delay: u32,
    armed: bool,
    countdown: bool,
    detonation_left: Option<u32>,
    seen_tick: u64,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
struct DeathRayInfo {
    owner: usize,
    phase: String,
    tick: u32,
    ox: f64,
    oy: f64,
    angle: f64,
    ex: f64,
    ey: f64,
}

#[derive(Clone, Debug)]
struct PathInfo {
    owner: usize,
    points: Vec<[f64; 2]>,
}

// ==================== Math & Geometry Helpers ====================

#[inline]
fn vec_to_angle(dx: f64, dy: f64) -> f64 {
    dx.atan2(-dy).to_degrees().rem_euclid(360.0)
}

#[inline]
fn angle_diff(cur: f64, tgt: f64) -> f64 {
    (tgt - cur + 180.0).rem_euclid(360.0) - 180.0
}

#[inline]
fn angle_to_dir(deg: f64) -> (f64, f64) {
    let r = deg.to_radians();
    (r.sin(), -r.cos())
}

#[inline]
fn dist_point_to_seg(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-9 {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len_sq).clamp(0.0, 1.0);
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

#[inline]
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

// ==================== Maze & Exact Physics ====================

#[derive(Default)]
struct MazeWorld {
    key: (u64, usize, usize),
    w: usize,
    h: usize,
    scale: f64,
    unit: f64,
    half_t: f64,
    tank_scale: f64,
    open: Vec<u8>,
    wall_segs: Vec<[f64; 4]>,
    wall_boxes: Vec<WallBox>,
}

impl MazeWorld {
    fn sync(&mut self, round: u64, w: usize, h: usize, scale: f64, walls: Vec<[f64; 4]>) {
        let key = (round, w, h);
        if self.key == key && !self.open.is_empty() {
            return;
        }
        self.key = key;
        self.w = w.max(1);
        self.h = h.max(1);
        self.scale = scale.max(1.0);
        self.unit = self.scale / 50.0;
        self.half_t = (self.scale / 16.0).floor();
        self.tank_scale = 0.55 * self.scale / 100.0;

        self.wall_boxes.clear();
        self.wall_boxes.reserve(walls.len());
        for &[x1, y1, x2, y2] in &walls {
            let fx1 = x1.floor();
            let fy1 = y1.floor();
            let fx2 = x2.floor();
            let fy2 = y2.floor();
            self.wall_boxes.push(WallBox {
                x0: fx1.min(fx2) - self.half_t,
                y0: fy1.min(fy2) - self.half_t,
                x1: fx1.max(fx2) + self.half_t,
                y1: fy1.max(fy2) + self.half_t,
            });
        }

        self.open.clear();
        self.open.resize(self.w * self.h, 0b1111);
        for x in 0..self.w {
            self.open[x] &= !1;
            self.open[(self.h - 1) * self.w + x] &= !4;
        }
        for y in 0..self.h {
            self.open[y * self.w] &= !8;
            self.open[y * self.w + self.w - 1] &= !2;
        }

        let s = self.scale;
        let eps = 0.05 * s;
        for &[x1, y1, x2, y2] in &walls {
            if (y1 - y2).abs() < eps {
                let r = (y1 / s).round() as isize;
                let c0 = (x1.min(x2) / s).round() as isize;
                let c1 = (x1.max(x2) / s).round() as isize;
                for c in c0..c1 {
                    if c >= 0 && (c as usize) < self.w {
                        let cx = c as usize;
                        if r > 0 && (r as usize) <= self.h {
                            self.open[(r as usize - 1) * self.w + cx] &= !4;
                        }
                        if r >= 0 && (r as usize) < self.h {
                            self.open[(r as usize) * self.w + cx] &= !1;
                        }
                    }
                }
            } else if (x1 - x2).abs() < eps {
                let c = (x1 / s).round() as isize;
                let r0 = (y1.min(y2) / s).round() as isize;
                let r1 = (y1.max(y2) / s).round() as isize;
                for r in r0..r1 {
                    if r >= 0 && (r as usize) < self.h {
                        let ry = r as usize;
                        if c > 0 && (c as usize) <= self.w {
                            self.open[ry * self.w + (c as usize - 1)] &= !2;
                        }
                        if c >= 0 && (c as usize) < self.w {
                            self.open[ry * self.w + (c as usize)] &= !8;
                        }
                    }
                }
            }
        }
        self.wall_segs = walls;
    }

    #[inline]
    fn point_hits_wall(&self, x: f64, y: f64) -> bool {
        if x < self.half_t || y < self.half_t
            || x > self.w as f64 * self.scale - self.half_t
            || y > self.h as f64 * self.scale - self.half_t
        {
            return true;
        }
        for wb in &self.wall_boxes {
            if x >= wb.x0 && x <= wb.x1 && y >= wb.y0 && y <= wb.y1 {
                return true;
            }
        }
        false
    }

    #[inline]
    fn has_clear_los(&self, ax: f64, ay: f64, bx: f64, by: f64) -> bool {
        for &[wx1, wy1, wx2, wy2] in &self.wall_segs {
            if seg_intersects(ax, ay, bx, by, wx1, wy1, wx2, wy2) {
                return false;
            }
        }
        true
    }

    /// Clear LOS checking wall thickness by sampling points along segment
    fn has_thick_los(&self, ax: f64, ay: f64, bx: f64, by: f64) -> bool {
        let dist = (bx - ax).hypot(by - ay);
        let steps = (dist / (self.half_t.max(2.0) * 0.9)).ceil() as usize;
        if steps == 0 {
            return true;
        }
        for i in 1..steps {
            let t = i as f64 / steps as f64;
            if self.point_hits_wall(ax + (bx - ax) * t, ay + (by - ay) * t) {
                return false;
            }
        }
        true
    }

    #[inline]
    fn cell_of(&self, x: f64, y: f64) -> (usize, usize) {
        let cx = ((x / self.scale).floor() as isize).clamp(0, self.w as isize - 1) as usize;
        let cy = ((y / self.scale).floor() as isize).clamp(0, self.h as isize - 1) as usize;
        (cx, cy)
    }

    #[inline]
    fn cell_center(&self, cx: usize, cy: usize) -> (f64, f64) {
        ((cx as f64 + 0.5) * self.scale, (cy as f64 + 0.5) * self.scale)
    }

    /// BFS returning (distance_in_cells, first_step_waypoint)
    fn bfs_route(&self, sx: f64, sy: f64, tx: f64, ty: f64) -> (usize, (f64, f64)) {
        let (scx, scy) = self.cell_of(sx, sy);
        let (tcx, tcy) = self.cell_of(tx, ty);
        if scx == tcx && scy == tcy {
            return (0, (tx, ty));
        }
        let n = self.w * self.h;
        let start = scy * self.w + scx;
        let goal = tcy * self.w + tcx;
        let mut parent = vec![usize::MAX; n];
        let mut dist = vec![usize::MAX; n];
        let mut q = VecDeque::with_capacity(n);
        parent[start] = start;
        dist[start] = 0;
        q.push_back(start);
        while let Some(cur) = q.pop_front() {
            if cur == goal {
                break;
            }
            let cx = cur % self.w;
            let cy = cur / self.w;
            let m = self.open[cur];
            let d = dist[cur] + 1;
            let nbs = [
                (m & 1 != 0 && cy > 0).then(|| (cy - 1) * self.w + cx),
                (m & 2 != 0 && cx + 1 < self.w).then(|| cy * self.w + cx + 1),
                (m & 4 != 0 && cy + 1 < self.h).then(|| (cy + 1) * self.w + cx),
                (m & 8 != 0 && cx > 0).then(|| cy * self.w + cx - 1),
            ];
            for nb in nbs.into_iter().flatten() {
                if parent[nb] == usize::MAX {
                    parent[nb] = cur;
                    dist[nb] = d;
                    q.push_back(nb);
                }
            }
        }
        if parent[goal] == usize::MAX {
            return (999, (tx, ty));
        }
        // Reconstruct path and look ahead 2 steps if clear thick LOS for smoother cornering
        let mut path = Vec::new();
        let mut cur = goal;
        while cur != start {
            path.push(cur);
            cur = parent[cur];
        }
        path.reverse();
        let wp = if path.len() >= 2 {
            let (x2, y2) = self.cell_center(path[1] % self.w, path[1] / self.w);
            if self.has_thick_los(sx, sy, x2, y2) {
                (x2, y2)
            } else {
                self.cell_center(path[0] % self.w, path[0] / self.w)
            }
        } else {
            let (x1, y1) = self.cell_center(path[0] % self.w, path[0] / self.w);
            if self.has_thick_los(sx, sy, tx, ty) {
                (tx, ty)
            } else {
                (x1, y1)
            }
        };
        (dist[goal], wp)
    }

    fn bfs_dist_map(&self, sx: f64, sy: f64) -> Vec<usize> {
        let (scx, scy) = self.cell_of(sx, sy);
        let n = self.w * self.h;
        let start = scy * self.w + scx;
        let mut dist = vec![usize::MAX; n];
        let mut q = VecDeque::with_capacity(n);
        dist[start] = 0;
        q.push_back(start);
        while let Some(cur) = q.pop_front() {
            let cx = cur % self.w;
            let cy = cur / self.w;
            let m = self.open[cur];
            let d = dist[cur] + 1;
            let nbs = [
                (m & 1 != 0 && cy > 0).then(|| (cy - 1) * self.w + cx),
                (m & 2 != 0 && cx + 1 < self.w).then(|| cy * self.w + cx + 1),
                (m & 4 != 0 && cy + 1 < self.h).then(|| (cy + 1) * self.w + cx),
                (m & 8 != 0 && cx > 0).then(|| cy * self.w + cx - 1),
            ];
            for nb in nbs.into_iter().flatten() {
                if dist[nb] == usize::MAX {
                    dist[nb] = d;
                    q.push_back(nb);
                }
            }
        }
        dist
    }

    /// Check if a point (px, py) hits tank at (tx, ty, tang) with optional local-px margin
    #[inline]
    fn point_hits_tank(&self, px: f64, py: f64, tx: f64, ty: f64, tang: f64, margin_px: f64) -> bool {
        let dx = px - tx;
        let dy = py - ty;
        let max_r = (56.0 + margin_px) * self.tank_scale;
        if dx * dx + dy * dy > max_r * max_r {
            return false;
        }
        let rad = tang.to_radians();
        let c = rad.cos();
        let s = rad.sin();
        let inv_ts = 1.0 / self.tank_scale;
        let lx = (dx * c + dy * s) * inv_ts;
        let ly = (-dx * s + dy * c) * inv_ts;
        // Hull rectangle
        if lx.abs() <= 30.5 + margin_px && ly.abs() <= 40.5 + margin_px {
            return true;
        }
        // Turret barrel
        if lx.abs() <= 8.5 + margin_px && ly >= -(55.0 + margin_px) && ly <= -40.5 {
            return true;
        }
        false
    }

    /// Check tank probe collision against walls using exact weapon-specific front probes from SDK table
    fn tank_collides_wall_weapon(&self, x: f64, y: f64, ang: f64, weapon: &str) -> bool {
        const BODY_PROBES: [(f64, f64); 12] = [
            (-30.5, -40.5), (30.5, -40.5), (0.0, -40.5),
            (-30.5, 40.5), (0.0, 40.5), (30.5, 40.5),
            (30.5, -20.0), (30.5, 0.0), (30.5, 20.0),
            (-30.5, -20.0), (-30.5, 0.0), (-30.5, 20.0),
        ];
        let rad = ang.to_radians();
        let c = rad.cos() * self.tank_scale;
        let s = rad.sin() * self.tank_scale;
        for &(lx, ly) in &BODY_PROBES {
            let wx = x + lx * c - ly * s;
            let wy = y + lx * s + ly * c;
            if self.point_hits_wall(wx, wy) {
                return true;
            }
        }
        // Weapon-specific front probes
        let front: &[(f64, f64)] = match weapon {
            "laser" => &[(-22.593, -48.6), (22.593, -48.6), (0.0, -62.891)],
            "frag" => &[(-7.5, -55.0), (7.5, -55.0)],
            "gatling" => &[(-7.5, -58.203), (7.5, -58.203)],
            "homing" => &[(-7.5, -60.534), (7.5, -60.534)],
            "remote" => &[(-7.5, -68.062), (7.5, -68.062)],
            "death_ray" => &[(-7.5, -50.309), (7.5, -50.309)],
            "mine" => &[(-9.55, -34.513), (9.55, -34.513)],
            _ => &[(-7.5, -53.281), (7.5, -53.281)],
        };
        for &(lx, ly) in front {
            let wx = x + lx * c - ly * s;
            let wy = y + lx * s + ly * c;
            if self.point_hits_wall(wx, wy) {
                return true;
            }
        }
        false
    }

    /// Simulate 1 tick of 5-key tank movement (faithful to 4399 5-substep rules, NO fake wall sliding!)
    fn sim_tank_tick(&self, mut x: f64, mut y: f64, mut ang: f64, fwd: bool, back: bool, left: bool, right: bool, weapon: &str) -> (f64, f64, f64) {
        let turn_per_tick = (if right { 10.0 } else { 0.0 }) - (if left { 10.0 } else { 0.0 });
        let speed_per_tick = (if fwd { 4.0 * self.unit } else { 0.0 }) - (if back { 2.5 * self.unit } else { 0.0 });

        if turn_per_tick == 0.0 && speed_per_tick == 0.0 {
            let snapped = ((ang / 10.0 + 0.5).floor() * 10.0).rem_euclid(360.0);
            if !self.tank_collides_wall_weapon(x, y, snapped, weapon) {
                ang = snapped;
            }
            return (x, y, ang);
        }

        // 5 substeps: turn then move; if blocked, cancel that substep (no fake axis sliding!)
        let dt = turn_per_tick / 5.0;
        let ds = speed_per_tick / 5.0;
        let mut blocked = false;
        for _ in 0..5 {
            if dt != 0.0 {
                let na = (ang + dt).rem_euclid(360.0);
                if !self.tank_collides_wall_weapon(x, y, na, weapon) {
                    ang = na;
                } else {
                    blocked = true;
                }
            }
            if ds != 0.0 {
                let (dx, dy) = angle_to_dir(ang);
                let nx = x + dx * ds;
                let ny = y + dy * ds;
                if !self.tank_collides_wall_weapon(nx, ny, ang, weapon) {
                    x = nx;
                    y = ny;
                } else {
                    blocked = true;
                }
            }
        }
        if !blocked {
            let snapped = ((ang / 10.0 + 0.5).floor() * 10.0).rem_euclid(360.0);
            if !self.tank_collides_wall_weapon(x, y, snapped, weapon) {
                ang = snapped;
            }
        }
        (x, y, ang)
    }

    /// Trace a homing missile's 50-tick straight startup flight to see where it activates
    fn trace_homing_startup(
        &self,
        mx: f64,
        my: f64,
        ang: f64,
        my_id: usize,
        my_team: Option<u64>,
        tanks: &[TankInfo],
    ) -> Option<(f64, f64, bool)> {
        let (dx, dy) = angle_to_dir(ang);
        let muzzle_dist = 0.28125 * self.scale;
        let mut x = mx + dx * muzzle_dist;
        let mut y = my + dy * muzzle_dist;
        if self.point_hits_wall(x, y) {
            return None;
        }
        let spd = 4.5 * self.unit;
        let mut vx = dx * spd;
        let mut vy = dy * spd;
        let mut bounced = false;
        for tick in 1..=50 {
            let (nx, ny, nvx, nvy) = self.step_bouncing_bullet(x, y, vx, vy, 5, &mut bounced);
            x = nx;
            y = ny;
            vx = nvx;
            vy = nvy;
            for t in tanks {
                if !t.alive {
                    continue;
                }
                let is_self = t.id == my_id;
                let is_ally = !is_self && my_team.is_some() && t.team == my_team;
                if is_self && tick <= 3 && !bounced {
                    continue;
                }
                let margin = if is_self || is_ally { 9.0 } else { -1.0 };
                if self.point_hits_tank(x, y, t.x, t.y, t.angle, margin) {
                    if is_self || is_ally {
                        return None; // Would hit self or ally during startup!
                    } else {
                        return Some((x, y, true)); // Direct hit on enemy during startup!
                    }
                }
            }
        }
        Some((x, y, false))
    }

    /// Advance a bouncing bullet/projectile by 1 tick with exact 7-substep corner reflection
    #[inline]
    fn step_bouncing_bullet(
        &self,
        mut x: f64,
        mut y: f64,
        mut vx: f64,
        mut vy: f64,
        substeps: usize,
        bounced: &mut bool,
    ) -> (f64, f64, f64, f64) {
        let inv = 1.0 / substeps as f64;
        for _ in 0..substeps {
            let svx = vx * inv;
            let svy = vy * inv;
            let nx = x + svx;
            let ny = y + svy;
            if self.point_hits_wall(nx, ny) {
                *bounced = true;
                let ok_fx = !self.point_hits_wall(x - svx, y + svy);
                let ok_fy = !self.point_hits_wall(x + svx, y - svy);
                if ok_fx && !ok_fy {
                    vx = -vx;
                    x -= svx;
                    y += svy;
                } else if !ok_fx && ok_fy {
                    vy = -vy;
                    x += svx;
                    y -= svy;
                } else {
                    vx = -vx;
                    vy = -vy;
                    x -= svx;
                    y -= svy;
                }
            } else {
                x = nx;
                y = ny;
            }
        }
        (x, y, vx, vy)
    }

    /// Trace a candidate normal bullet shot fired right now at angle `ang` from `(mx, my)`.
    /// Returns (hit_tank_id, hit_tick, bounces, hit_self_tick, hit_ally_tick).
    fn trace_shot(
        &self,
        mx: f64,
        my: f64,
        ang: f64,
        my_id: usize,
        my_team: Option<u64>,
        tanks: &[TankInfo],
        max_ticks: usize,
        lead_enemies: bool,
    ) -> ShotTrace {
        let (dx, dy) = angle_to_dir(ang);
        let muzzle_dist = 0.28125 * self.scale;
        let mut x = mx + dx * muzzle_dist;
        let mut y = my + dy * muzzle_dist;
        // If muzzle is inside a wall, firing immediately bounces back at us!
        if self.point_hits_wall(x, y) {
            return ShotTrace {
                hit_enemy: None,
                enemy_tick: 999,
                bounces: 1,
                hit_self_tick: Some(1),
                hit_ally_tick: None,
            };
        }
        let spd = 4.5 * self.unit;
        let mut vx = dx * spd;
        let mut vy = dy * spd;
        let mut bounced = false;
        let mut bounces = 0usize;

        // Track remaining shield impacts for tanks in this trace
        let mut shield_left: [usize; 8] = [0; 8];
        for t in tanks {
            if t.id < 8 {
                shield_left[t.id] = t.shield_impacts_left;
            }
        }

        let mut res = ShotTrace {
            hit_enemy: None,
            enemy_tick: 999,
            bounces: 0,
            hit_self_tick: None,
            hit_ally_tick: None,
        };

        for tick in 1..=max_ticks {
            let prev_bounced = bounced;
            let (nx, ny, nvx, nvy) = self.step_bouncing_bullet(x, y, vx, vy, 7, &mut bounced);
            if bounced && !prev_bounced {
                bounces += 1;
            } else if (nvx - vx).abs() > 1e-6 || (nvy - vy).abs() > 1e-6 {
                bounces += 1;
            }
            x = nx;
            y = ny;
            vx = nvx;
            vy = nvy;

            // Check shield deflections first (ignores walls!)
            let mut deflected = false;
            for t in tanks {
                if !t.alive || t.id >= 8 || shield_left[t.id] == 0 {
                    continue;
                }
                let is_self_immune = t.id == my_id && tick == 1 && !bounced;
                if is_self_immune {
                    continue;
                }
                let tx = if lead_enemies && t.id != my_id { t.x + t.vx * (tick.min(18) as f64) } else { t.x };
                let ty = if lead_enemies && t.id != my_id { t.y + t.vy * (tick.min(18) as f64) } else { t.y };
                let r = t.shield_radius.max(35.0 * self.unit);
                let sdx = x - tx;
                let sdy = y - ty;
                if sdx * sdx + sdy * sdy <= r * r {
                    shield_left[t.id] -= 1;
                    bounced = true;
                    bounces += 1;
                    let d = sdx.hypot(sdy).max(1e-6);
                    let nx_s = sdx / d;
                    let ny_s = sdy / d;
                    vx = nx_s * spd;
                    vy = ny_s * spd;
                    x = tx + nx_s * (r + 1.0);
                    y = ty + ny_s * (r + 1.0);
                    deflected = true;
                    break;
                }
            }
            if deflected {
                continue;
            }

            // Check tank hits
            for t in tanks {
                if !t.alive {
                    continue;
                }
                let is_self = t.id == my_id;
                if is_self && tick == 1 && !bounced {
                    continue;
                }
                let is_ally = !is_self && my_team.is_some() && t.team == my_team;
                let (tx, ty) = if lead_enemies && !is_self && !is_ally {
                    // Only lead if predicted position doesn't clip into wall
                    let lt = (tick as f64).min(18.0);
                    let px = t.x + t.vx * lt;
                    let py = t.y + t.vy * lt;
                    if !self.point_hits_wall(px, py) { (px, py) } else { (t.x, t.y) }
                } else {
                    (t.x, t.y)
                };
                // Use generous margin for self/ally safety, tighter margin for enemy hit confidence
                let margin = if is_self || is_ally { 8.0 } else { -2.0 };
                if self.point_hits_tank(x, y, tx, ty, t.angle, margin) {
                    if is_self {
                        if res.hit_self_tick.is_none() {
                            res.hit_self_tick = Some(tick);
                        }
                        return res;
                    } else if is_ally {
                        if res.hit_ally_tick.is_none() {
                            res.hit_ally_tick = Some(tick);
                        }
                        return res;
                    } else {
                        res.hit_enemy = Some(t.id);
                        res.enemy_tick = tick;
                        res.bounces = bounces;
                        return res;
                    }
                }
            }
        }
        res
    }

    /// Trace full 560-unit laser path from (mx, my) at angle `ang`.
    /// Pierces shields! First 7 units not deadly.
    fn trace_laser(
        &self,
        mx: f64,
        my: f64,
        ang: f64,
        my_id: usize,
        my_team: Option<u64>,
        tanks: &[TankInfo],
    ) -> LaserTrace {
        let (dx, dy) = angle_to_dir(ang);
        let muzzle_dist = 0.28125 * self.scale;
        let mut x = mx + dx * muzzle_dist;
        let mut y = my + dy * muzzle_dist;
        if self.point_hits_wall(x, y) {
            return LaserTrace { hit_enemy: None, dist_units: 999.0, hit_self: true, hit_ally: false };
        }
        let step_len = 1.0 * self.unit;
        let mut vx = dx * step_len;
        let mut vy = dy * step_len;
        let max_steps = 560usize;

        for step in 1..=max_steps {
            let nx = x + vx;
            let ny = y + vy;
            if self.point_hits_wall(nx, ny) {
                let ok_fx = !self.point_hits_wall(x - vx, y + vy);
                let ok_fy = !self.point_hits_wall(x + vx, y - vy);
                if ok_fx && !ok_fy {
                    vx = -vx;
                    x += vx;
                    y += vy;
                } else if !ok_fx && ok_fy {
                    vy = -vy;
                    x += vx;
                    y += vy;
                } else {
                    vx = -vx;
                    vy = -vy;
                    x += vx;
                    y += vy;
                }
            } else {
                x = nx;
                y = ny;
            }
            if step <= 7 {
                continue;
            }
            for t in tanks {
                if !t.alive {
                    continue;
                }
                let is_self = t.id == my_id;
                let is_ally = !is_self && my_team.is_some() && t.team == my_team;
                let margin = if is_self || is_ally { 9.0 } else { -1.0 };
                if self.point_hits_tank(x, y, t.x, t.y, t.angle, margin) {
                    if is_self {
                        return LaserTrace { hit_enemy: None, dist_units: step as f64, hit_self: true, hit_ally: false };
                    } else if is_ally {
                        return LaserTrace { hit_enemy: None, dist_units: step as f64, hit_self: false, hit_ally: true };
                    } else {
                        return LaserTrace { hit_enemy: Some(t.id), dist_units: step as f64, hit_self: false, hit_ally: false };
                    }
                }
            }
        }
        LaserTrace { hit_enemy: None, dist_units: 999.0, hit_self: false, hit_ally: false }
    }
}

struct ShotTrace {
    hit_enemy: Option<usize>,
    enemy_tick: usize,
    bounces: usize,
    hit_self_tick: Option<usize>,
    hit_ally_tick: Option<usize>,
}

struct LaserTrace {
    hit_enemy: Option<usize>,
    dist_units: f64,
    hit_self: bool,
    hit_ally: bool,
}

// ==================== Threat Prediction Table ====================

const HORIZON: usize = 26;

struct ThreatTimeline {
    /// For each tick t in 0..HORIZON, list of (x, y, owner, is_normal_bullet, first_tick_immune)
    points: [Vec<(f64, f64, usize, bool, bool)>; HORIZON],
}

impl ThreatTimeline {
    fn build(
        maze: &MazeWorld,
        bullets: &[BulletInfo],
        projs: &[ProjInfo],
        my_id: usize,
        tanks: &[TankInfo],
    ) -> Self {
        let mut points: [Vec<(f64, f64, usize, bool, bool)>; HORIZON] = std::array::from_fn(|_| Vec::new());

        // Normal bullets
        for b in bullets {
            let mut x = b.x;
            let mut y = b.y;
            let mut vx = b.vx;
            let mut vy = b.vy;
            let mut bounced = b.ticks_left < 250;
            let mut tl = b.ticks_left;
            for t in 0..HORIZON {
                if tl == 0 {
                    break;
                }
                let (nx, ny, nvx, nvy) = maze.step_bouncing_bullet(x, y, vx, vy, 7, &mut bounced);
                x = nx;
                y = ny;
                vx = nvx;
                vy = nvy;
                let immune = b.owner == my_id && t == 0 && tl == 250 && !bounced;
                points[t].push((x, y, b.owner, true, immune));
                tl -= 1;
            }
        }

        // Special projectiles
        for p in projs {
            match p.kind.as_str() {
                "fragment" => {
                    let mut x = p.x;
                    let mut y = p.y;
                    let mut dead = false;
                    for t in 0..HORIZON {
                        if dead {
                            break;
                        }
                        // Check substeps for wall stop
                        for _ in 0..4 {
                            let nx = x + p.vx * 0.25;
                            let ny = y + p.vy * 0.25;
                            if maze.point_hits_wall(nx, ny) {
                                dead = true;
                                break;
                            }
                            x = nx;
                            y = ny;
                        }
                        if !dead {
                            points[t].push((x, y, p.owner, false, false));
                        }
                    }
                }
                "gatling" | "frag" => {
                    let mut x = p.x;
                    let mut y = p.y;
                    let mut vx = p.vx;
                    let mut vy = p.vy;
                    let mut bounced = false;
                    let mut tl = p.ticks_left.unwrap_or(100);
                    for t in 0..HORIZON {
                        if tl == 0 {
                            break;
                        }
                        let (nx, ny, nvx, nvy) = maze.step_bouncing_bullet(x, y, vx, vy, 7, &mut bounced);
                        x = nx;
                        y = ny;
                        vx = nvx;
                        vy = nvy;
                        points[t].push((x, y, p.owner, false, false));
                        tl -= 1;
                    }
                }
                "homing" | "remote" => {
                    let mut x = p.x;
                    let mut y = p.y;
                    let mut vx = p.vx;
                    let mut vy = p.vy;
                    let mut bounced = false;
                    let mut tl = p.ticks_left.unwrap_or(150);
                    let me_pos = tanks.iter().find(|tk| tk.id == my_id).map(|tk| (tk.x, tk.y));
                    let spd = vx.hypot(vy).max(4.5 * maze.unit);
                    for t in 0..HORIZON {
                        if tl == 0 {
                            break;
                        }
                        // If homing past startup (tl <= 200) or enemy remote, gently curve prediction toward us
                        if (p.kind == "homing" && tl <= 200) || (p.kind == "remote" && p.owner != my_id) {
                            if let Some((mx, my)) = me_pos {
                                let to_x = mx - x;
                                let to_y = my - y;
                                let d = to_x.hypot(to_y).max(1e-6);
                                let turn_w = if p.kind == "remote" { 0.14 } else { 0.10 };
                                let nvx = vx * (1.0 - turn_w) + (to_x / d) * spd * turn_w;
                                let nvy = vy * (1.0 - turn_w) + (to_y / d) * spd * turn_w;
                                let nd = nvx.hypot(nvy).max(1e-6);
                                vx = nvx / nd * spd;
                                vy = nvy / nd * spd;
                            }
                        }
                        let (nx, ny, nvx, nvy) = maze.step_bouncing_bullet(x, y, vx, vy, 5, &mut bounced);
                        x = nx;
                        y = ny;
                        vx = nvx;
                        vy = nvy;
                        points[t].push((x, y, p.owner, false, false));
                        tl -= 1;
                    }
                }
                _ => {}
            }
        }

        Self { points }
    }
}

// ==================== Persistent Bot State ====================

struct BotState {
    maze: MazeWorld,
    last_round: u64,
    prev_fire: bool,
    prev_tanks: Vec<(usize, f64, f64, f64)>, // (id, x, y, angle)
    known_mines: Vec<MineInfo>,
    pos_history: VecDeque<(f64, f64)>,
    unstuck_ticks: u32,
    unstuck_dir: i8,

    // Thought & Say state
    last_thought_tick: u64,
    last_thought: String,
    last_say_tick: u64,
    last_say_text: String,

    // Team coordination blackboard (parsed from team_msgs)
    team_focus_target: Option<(usize, u64)>,       // (enemy_id, expire_tick)
    team_claimed_crates: Vec<(usize, usize, u64)>, // (cx, cy, expire_tick)
    team_warn_cells: Vec<(usize, usize, u64)>,     // (cx, cy, expire_tick)
    team_fire_warn_until: u64,
}

impl BotState {
    fn new() -> Self {
        Self {
            maze: MazeWorld::default(),
            last_round: u64::MAX,
            prev_fire: false,
            prev_tanks: Vec::new(),
            known_mines: Vec::new(),
            pos_history: VecDeque::with_capacity(32),
            unstuck_ticks: 0,
            unstuck_dir: 1,
            last_thought_tick: 0,
            last_thought: String::new(),
            last_say_tick: 0,
            last_say_text: String::new(),
            team_focus_target: None,
            team_claimed_crates: Vec::new(),
            team_warn_cells: Vec::new(),
            team_fire_warn_until: 0,
        }
    }

    fn reset_round(&mut self, round: u64) {
        self.last_round = round;
        self.prev_fire = false;
        self.prev_tanks.clear();
        self.known_mines.clear();
        self.pos_history.clear();
        self.unstuck_ticks = 0;
        self.last_thought_tick = 0;
        self.last_thought.clear();
        self.last_say_tick = 0;
        self.last_say_text.clear();
        self.team_focus_target = None;
        self.team_claimed_crates.clear();
        self.team_warn_cells.clear();
        self.team_fire_warn_until = 0;
    }

    fn parse_team_msgs(&mut self, root: &JsonVal, tick: u64) {
        // Prune expired blackboard entries
        if let Some((_, exp)) = self.team_focus_target {
            if tick > exp {
                self.team_focus_target = None;
            }
        }
        self.team_claimed_crates.retain(|&(_, _, exp)| tick <= exp);
        self.team_warn_cells.retain(|&(_, _, exp)| tick <= exp);

        let Some(msgs) = root.get("team_msgs").and_then(|v| v.as_arr()) else {
            return;
        };
        for m in msgs {
            let Some(text) = m.get("text").and_then(|v| v.as_str()) else {
                continue;
            };
            // Parse target callout: "集火2号" or "我盯3号"
            if let Some(pos) = text.find("集火").or_else(|| text.find("我盯")) {
                let after = &text[pos..];
                if let Some(d) = after.chars().find(|c| c.is_ascii_digit()) {
                    if let Some(id) = d.to_digit(10) {
                        self.team_focus_target = Some((id as usize, tick + 75));
                    }
                }
            }
            // Parse crate claim: "抢(cx,cy)箱"
            if text.contains("箱") {
                if let Some((cx, cy)) = parse_paren_coords(text) {
                    self.team_claimed_crates.push((cx, cy, tick + 55));
                }
            }
            // Parse mine warning: "雷" + "(cx,cy)"
            if text.contains("雷") {
                if let Some((cx, cy)) = parse_paren_coords(text) {
                    self.team_warn_cells.push((cx, cy, tick + 300));
                }
            }
            // Parse special weapon warning
            if text.contains("死光") || text.contains("激光") || text.contains("破片") {
                self.team_fire_warn_until = self.team_fire_warn_until.max(tick + 35);
            }
        }
    }

    fn update_mines(&mut self, root: &JsonVal, tick: u64) {
        let scale = self.maze.scale;
        // Process events for detonated mines & newly settled mines
        if let Some(events) = root.get("events").and_then(|v| v.as_arr()) {
            for ev in events {
                let kind = ev.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                if kind == "detonated" {
                    let w = ev.get("weapon").and_then(|v| v.as_str()).unwrap_or("");
                    if w == "mine" {
                        let ex = ev.get("x").and_then(|v| v.as_f64()).unwrap_or(-9999.0);
                        let ey = ev.get("y").and_then(|v| v.as_f64()).unwrap_or(-9999.0);
                        self.known_mines.retain(|m| (m.x - ex).hypot(m.y - ey) > 0.35 * scale);
                    }
                } else if kind == "mine_settled" {
                    let owner = ev.get("owner").and_then(|v| v.as_usize()).unwrap_or(99);
                    let ex = ev.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let ey = ev.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let exists = self.known_mines.iter_mut().find(|m| (m.x - ex).hypot(m.y - ey) < 0.25 * scale);
                    if let Some(m) = exists {
                        m.x = ex;
                        m.y = ey;
                        m.seen_tick = tick;
                    } else {
                        self.known_mines.push(MineInfo {
                            owner,
                            x: ex,
                            y: ey,
                            trigger_radius: 6.25 * self.maze.unit,
                            deadly_delay: 0,
                            armed: false,
                            countdown: false,
                            detonation_left: None,
                            seen_tick: tick,
                        });
                    }
                }
            }
        }

        // Update from visible mines in obs.mines
        if let Some(mines) = root.get("mines").and_then(|v| v.as_arr()) {
            for mv in mines {
                let owner = mv.get("owner").and_then(|v| v.as_usize()).unwrap_or(99);
                let mx = mv.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let my = mv.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let tr = mv.get("trigger_radius").and_then(|v| v.as_f64()).unwrap_or(6.25 * self.maze.unit);
                let dd = mv.get("deadly_delay").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let armed = mv.get("armed").and_then(|v| v.as_bool()).unwrap_or(false);
                let countdown = mv.get("countdown").and_then(|v| v.as_bool()).unwrap_or(false);
                let det_left = mv.get("detonation_left").and_then(|v| v.as_u64()).map(|v| v as u32);

                if let Some(existing) = self.known_mines.iter_mut().find(|m| (m.x - mx).hypot(m.y - my) < 0.35 * scale) {
                    existing.x = mx;
                    existing.y = my;
                    existing.trigger_radius = tr;
                    existing.deadly_delay = dd;
                    existing.armed = armed;
                    existing.countdown = countdown;
                    existing.detonation_left = det_left;
                    existing.seen_tick = tick;
                } else {
                    self.known_mines.push(MineInfo {
                        owner,
                        x: mx,
                        y: my,
                        trigger_radius: tr,
                        deadly_delay: dd,
                        armed,
                        countdown,
                        detonation_left: det_left,
                        seen_tick: tick,
                    });
                }
            }
        }
        // Decrement deadly_delay for cloaked/remembered mines not updated this tick
        for m in &mut self.known_mines {
            if m.seen_tick < tick && m.deadly_delay > 0 {
                m.deadly_delay -= 1;
            }
        }
    }

    fn emit_thought(&mut self, tick: u64, text: &str) -> Option<String> {
        if text.is_empty() {
            return None;
        }
        // Respect 5-tick cooldown, refresh if text changed or expired (>= 45 ticks)
        if tick == 0 || (tick >= self.last_thought_tick + 5 && (text != self.last_thought || tick >= self.last_thought_tick + 45)) {
            self.last_thought_tick = tick;
            self.last_thought = text.to_string();
            Some(text.to_string())
        } else {
            None
        }
    }

    fn emit_say(&mut self, tick: u64, my_team: Option<u64>, text: Option<String>, urgent: bool) -> Option<String> {
        my_team?;
        let s = text?;
        if s.is_empty() {
            return None;
        }
        let min_gap = if urgent { 6 } else { 18 };
        if tick > 0 && tick < self.last_say_tick + min_gap {
            return None;
        }
        if s == self.last_say_text && tick < self.last_say_tick + 60 {
            return None;
        }
        self.last_say_tick = tick;
        self.last_say_text = s.clone();
        Some(s)
    }

    fn decide(&mut self, root: &JsonVal) -> (bool, bool, bool, bool, bool, Option<String>, Option<String>) {
        let round = root.get("round").and_then(|v| v.as_u64()).unwrap_or(1);
        let tick = root.get("tick").and_then(|v| v.as_u64()).unwrap_or(0);
        if round != self.last_round {
            self.reset_round(round);
        }

        let phase = root.get("phase").and_then(|v| v.as_str()).unwrap_or("playing");
        let Some(me) = root.get("me") else {
            return (false, false, false, false, false, None, None);
        };
        let alive = me.get("alive").and_then(|v| v.as_bool()).unwrap_or(false);
        if !alive || (phase != "playing" && phase != "aftermath") {
            self.prev_fire = false;
            return (false, false, false, false, false, None, None);
        }

        // Parse maze
        if let Some(maze) = root.get("maze") {
            let mw = maze.get("width").and_then(|v| v.as_usize()).unwrap_or(5);
            let mh = maze.get("height").and_then(|v| v.as_usize()).unwrap_or(5);
            let scale = maze.get("scale").and_then(|v| v.as_f64()).unwrap_or(64.0);
            if self.maze.key != (round, mw, mh) || self.maze.open.is_empty() {
                let mut walls = Vec::new();
                if let Some(warr) = maze.get("walls").and_then(|v| v.as_arr()) {
                    walls.reserve(warr.len());
                    for w in warr {
                        if let Some(a) = w.as_arr() {
                            if a.len() >= 4 {
                                walls.push([
                                    a[0].as_f64().unwrap_or(0.0),
                                    a[1].as_f64().unwrap_or(0.0),
                                    a[2].as_f64().unwrap_or(0.0),
                                    a[3].as_f64().unwrap_or(0.0),
                                ]);
                            }
                        }
                    }
                }
                self.maze.sync(round, mw, mh, scale, walls);
            }
        }

        let my_id = me.get("id").and_then(|v| v.as_usize()).unwrap_or(0);
        let my_team = me.get("team").and_then(|v| v.as_u64());
        let mx = me.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let my = me.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let mang = me.get("angle").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let weapon = me.get("weapon").and_then(|v| v.as_str()).unwrap_or("bullet");
        let live_bullets = me.get("live_bullets").and_then(|v| v.as_usize()).unwrap_or(0);
        let max_bullets = me.get("max_bullets").and_then(|v| v.as_usize()).unwrap_or(5);
        let control_locked = me.get("control_locked").and_then(|v| v.as_bool()).unwrap_or(false);
        let mines_left = me.get("mines_left").and_then(|v| v.as_u64()).unwrap_or(0);
        let gatling_active = me.get("gatling").and_then(|g| g.get("active")).and_then(|v| v.as_bool()).unwrap_or(false);
        let my_shield_left = me.get("equipment")
            .filter(|e| e.get("kind").and_then(|v| v.as_str()) == Some("shield"))
            .and_then(|e| e.get("impacts_left").and_then(|v| v.as_usize()))
            .unwrap_or(0);
        let has_el_toro = me.get("equipment")
            .and_then(|e| e.get("kind")).and_then(|v| v.as_str()) == Some("el_toro");

        // Update team messages & mine memory
        self.parse_team_msgs(root, tick);
        self.update_mines(root, tick);

        // Parse tanks & velocities
        let mut tanks = Vec::new();
        if let Some(tarr) = root.get("tanks").and_then(|v| v.as_arr()) {
            for t in tarr {
                let tid = t.get("id").and_then(|v| v.as_usize()).unwrap_or(99);
                let tx = t.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let ty = t.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let tang = t.get("angle").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let talive = t.get("alive").and_then(|v| v.as_bool()).unwrap_or(false);
                let (vx, vy) = self.prev_tanks.iter()
                    .find(|p| p.0 == tid)
                    .map(|p| (tx - p.1, ty - p.2))
                    .unwrap_or((0.0, 0.0));
                let mut shield_radius = 0.0;
                let mut shield_impacts_left = 0;
                let mut el_toro_phase = None;
                let mut el_toro_ticks = 0;
                if let Some(eq) = t.get("equipment") {
                    match eq.get("kind").and_then(|v| v.as_str()) {
                        Some("shield") => {
                            shield_radius = eq.get("radius").and_then(|v| v.as_f64()).unwrap_or(35.0 * self.maze.unit);
                            shield_impacts_left = eq.get("impacts_left").and_then(|v| v.as_usize()).unwrap_or(0);
                        }
                        Some("el_toro") => {
                            el_toro_phase = eq.get("phase").and_then(|v| v.as_str()).map(|s| s.to_string());
                            el_toro_ticks = eq.get("ticks").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                        }
                        _ => {}
                    }
                }
                tanks.push(TankInfo {
                    id: tid,
                    team: t.get("team").and_then(|v| v.as_u64()),
                    x: tx,
                    y: ty,
                    vx,
                    vy,
                    angle: tang,
                    alive: talive,
                    weapon: t.get("weapon").and_then(|v| v.as_str()).unwrap_or("bullet").to_string(),
                    control_locked: t.get("control_locked").and_then(|v| v.as_bool()).unwrap_or(false),
                    shield_radius,
                    shield_impacts_left,
                    el_toro_phase,
                    el_toro_ticks,
                });
            }
        }
        self.prev_tanks.clear();
        for t in &tanks {
            self.prev_tanks.push((t.id, t.x, t.y, t.angle));
        }

        // Parse bullets
        let mut bullets = Vec::new();
        if let Some(barr) = root.get("bullets").and_then(|v| v.as_arr()) {
            for b in barr {
                bullets.push(BulletInfo {
                    owner: b.get("owner").and_then(|v| v.as_usize()).unwrap_or(99),
                    x: b.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    y: b.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    vx: b.get("vx").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    vy: b.get("vy").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    ticks_left: b.get("ticks_left").and_then(|v| v.as_u64()).unwrap_or(200) as u32,
                });
            }
        }

        // Parse special projectiles
        let mut projs = Vec::new();
        if let Some(parr) = root.get("projectiles").and_then(|v| v.as_arr()) {
            for p in parr {
                projs.push(ProjInfo {
                    kind: p.get("kind").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    owner: p.get("owner").and_then(|v| v.as_usize()).unwrap_or(99),
                    x: p.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    y: p.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    vx: p.get("vx").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    vy: p.get("vy").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    angle: p.get("angle").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    ticks_left: p.get("ticks_left").and_then(|v| v.as_u64()).map(|v| v as u32),
                });
            }
        }

        // Parse crates (including unlanded! SDK: crates can be picked up before landing)
        let mut crates = Vec::new();
        if let Some(carr) = root.get("crates").and_then(|v| v.as_arr()) {
            for c in carr {
                crates.push(CrateInfo {
                    x: c.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    y: c.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    weapon: c.get("weapon").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    equip: c.get("equip").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    landed: c.get("landed").and_then(|v| v.as_bool()).unwrap_or(false),
                });
            }
        }

        // Parse lasers, aimers, death_rays
        let mut lasers = Vec::new();
        if let Some(larr) = root.get("lasers").and_then(|v| v.as_arr()) {
            for l in larr {
                let owner = l.get("owner").and_then(|v| v.as_usize()).unwrap_or(99);
                let mut pts = Vec::new();
                if let Some(parr) = l.get("points").and_then(|v| v.as_arr()) {
                    for pt in parr {
                        if let Some(a) = pt.as_arr() {
                            if a.len() >= 2 {
                                pts.push([a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0)]);
                            }
                        }
                    }
                }
                lasers.push(PathInfo { owner, points: pts });
            }
        }

        let mut aimers = Vec::new();
        if let Some(aarr) = root.get("aimers").and_then(|v| v.as_arr()) {
            for l in aarr {
                let owner = l.get("owner").and_then(|v| v.as_usize()).unwrap_or(99);
                let mut pts = Vec::new();
                if let Some(parr) = l.get("points").and_then(|v| v.as_arr()) {
                    for pt in parr {
                        if let Some(a) = pt.as_arr() {
                            if a.len() >= 2 {
                                pts.push([a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0)]);
                            }
                        }
                    }
                }
                aimers.push(PathInfo { owner, points: pts });
            }
        }

        let mut death_rays = Vec::new();
        if let Some(darr) = root.get("death_rays").and_then(|v| v.as_arr()) {
            for d in darr {
                let origin = d.get("origin").and_then(|v| v.as_arr());
                let end = d.get("end").and_then(|v| v.as_arr());
                let (ox, oy) = origin.map_or((0.0, 0.0), |a| {
                    (a.first().and_then(|v| v.as_f64()).unwrap_or(0.0), a.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0))
                });
                let (ex, ey) = end.map_or((0.0, 0.0), |a| {
                    (a.first().and_then(|v| v.as_f64()).unwrap_or(0.0), a.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0))
                });
                death_rays.push(DeathRayInfo {
                    owner: d.get("owner").and_then(|v| v.as_usize()).unwrap_or(99),
                    phase: d.get("phase").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    tick: d.get("tick").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                    ox,
                    oy,
                    angle: d.get("angle").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    ex,
                    ey,
                });
            }
        }

        // Partition enemies and allies
        let enemies: Vec<&TankInfo> = tanks.iter()
            .filter(|t| t.alive && t.id != my_id && (my_team.is_none() || t.team != my_team))
            .collect();
        let allies: Vec<&TankInfo> = tanks.iter()
            .filter(|t| t.alive && t.id != my_id && my_team.is_some() && t.team == my_team)
            .collect();

        // ==================== 1. Remote Missile Control ====================
        if let Some(rc) = me.get("my_rc_missile").filter(|v| !matches!(v, JsonVal::Null)) {
            let rx = rc.get("x").and_then(|v| v.as_f64()).unwrap_or(mx);
            let ry = rc.get("y").and_then(|v| v.as_f64()).unwrap_or(my);
            let rang = rc.get("angle").and_then(|v| v.as_f64()).unwrap_or(mang);
            let rvx = rc.get("vx").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let rvy = rc.get("vy").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let vel_ang = if rvx.hypot(rvy) > 0.1 { vec_to_angle(rvx, rvy) } else { rang };
            // Blend velocity angle with command angle to compensate for RC turn lag
            let eff_ang = (vel_ang + angle_diff(vel_ang, rang) * 0.45).rem_euclid(360.0);

            if let Some(target_e) = enemies.iter().min_by(|a, b| {
                let da = self.maze.bfs_route(rx, ry, a.x, a.y).0;
                let db = self.maze.bfs_route(rx, ry, b.x, b.y).0;
                da.cmp(&db).then_with(|| (a.x - rx).hypot(a.y - ry).total_cmp(&(b.x - rx).hypot(b.y - ry)))
            }) {
                let (_, (wx, wy)) = self.maze.bfs_route(rx, ry, target_e.x, target_e.y);
                let tgt_ang = vec_to_angle(wx - rx, wy - ry);
                let diff = angle_diff(eff_ang, tgt_ang);
                self.prev_fire = false;
                let thought = self.emit_thought(tick, "遥控追踪");
                return (false, false, diff < -5.0, diff > 5.0, false, thought, None);
            }
            self.prev_fire = false;
            return (false, false, false, false, false, self.emit_thought(tick, "遥控巡航"), None);
        }

        // ==================== 2. Threat Timeline & Survival Planning ====================
        let timeline = ThreatTimeline::build(&self.maze, &bullets, &projs, my_id, &tanks);

        // Precompute distance map from our position
        let dist_map = self.maze.bfs_dist_map(mx, my);
        let scale = self.maze.scale;

        // ==================== 3. Aftermath Survival Mode ====================
        if phase == "aftermath" || enemies.is_empty() {
            let (f, b, l, r, _) = self.choose_best_move(
                mx, my, mang, weapon, my_shield_left,
                &timeline, &lasers, &aimers, &death_rays, &tanks, my_id, my_team,
                (mx, my), None, false,
            );
            self.prev_fire = false;
            let thought = self.emit_thought(tick, "残局保命");
            let say = self.emit_say(tick, my_team, Some("残局稳住，别吃弹".to_string()), false);
            return (f, b, l, r, false, thought, say);
        }

        // ==================== 4. Frag Manual Detonation Check ====================
        let mut frag_detonate = false;
        let mut say_cand: Option<(String, bool)> = None;
        if let Some(frag) = me.get("my_frag").filter(|v| !matches!(v, JsonVal::Null)) {
            if frag.get("can_detonate").and_then(|v| v.as_bool()).unwrap_or(false) {
                let fx = frag.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let fy = frag.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let fvx = frag.get("vx").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let fvy = frag.get("vy").and_then(|v| v.as_f64()).unwrap_or(0.0);

                // Check safety for self & all allies
                let self_d = (fx - mx).hypot(fy - my);
                let self_safe = self_d > 1.25 * scale || !self.maze.has_clear_los(fx, fy, mx, my);
                let allies_safe = allies.iter().all(|a| {
                    let ad = (fx - a.x).hypot(fy - a.y);
                    ad > 1.25 * scale || !self.maze.has_clear_los(fx, fy, a.x, a.y)
                });
                if self_safe && allies_safe {
                    // Detonate if any enemy is within lethal LOS range and frag is at/past closest approach or very close
                    for e in &enemies {
                        let ed = (fx - e.x).hypot(fy - e.y);
                        if ed < 1.35 * scale && self.maze.has_clear_los(fx, fy, e.x, e.y) {
                            let next_d = (fx + fvx - e.x).hypot(fy + fvy - e.y);
                            if ed < 0.72 * scale || next_d >= ed {
                                frag_detonate = true;
                                say_cand = Some(("破片引爆，注意退后".to_string(), true));
                                break;
                            }
                        }
                    }
                }
            }
        }

        // ==================== 5. Target Selection (Enemy & Crate) ====================
        // Score enemies by maze distance, euclidean distance, team focus, pincer/role-splitting, and FFA third-party awareness
        let focus_id = self.team_focus_target.map(|(id, _)| id);
        let is_ffa_multi = my_team.is_none() && enemies.len() >= 2;
        let best_enemy = *enemies.iter().min_by(|a, b| {
            let score = |e: &&TankInfo| -> f64 {
                let (ecx, ecy) = self.maze.cell_of(e.x, e.y);
                let md = dist_map[ecy * self.maze.w + ecx] as f64;
                let ed = (e.x - mx).hypot(e.y - my) / scale;
                let mut s = md * 1.15 + ed * 0.65;
                if Some(e.id) == focus_id {
                    s -= 1.2;
                }
                if e.control_locked {
                    s -= 1.5; // Free kill on locked enemy!
                }
                // In multi-enemy team fights, split pressure if a teammate is already much closer to this enemy
                if !allies.is_empty() && enemies.len() >= 2 {
                    let ally_already_on = allies.iter().any(|al| {
                        let ad = (al.x - e.x).hypot(al.y - e.y) / scale;
                        ad < 1.8 && ad + 0.8 < ed
                    });
                    if ally_already_on {
                        s += 1.6;
                    }
                }
                // In 4p/8p FFA, avoid diving into a 3-way cluster; prefer isolated targets
                if is_ffa_multi {
                    let nearby_others = enemies.iter()
                        .filter(|o| o.id != e.id && (o.x - e.x).hypot(o.y - e.y) < 2.2 * scale)
                        .count();
                    s += (nearby_others as f64) * 1.1;
                }
                s
            };
            score(a).total_cmp(&score(b))
        }).unwrap();

        let (ecx, ecy) = self.maze.cell_of(best_enemy.x, best_enemy.y);
        let enemy_maze_dist = dist_map[ecy * self.maze.w + ecx];
        let enemy_euclid = (best_enemy.x - mx).hypot(best_enemy.y - my);

        // Decide whether to go for a crate
        let mut nav_target = (best_enemy.x, best_enemy.y);
        let mut going_for_crate = false;
        let mut flanking = false;
        let want_crate = weapon == "bullet" || (my_shield_left == 0 && !has_el_toro);
        if want_crate && !crates.is_empty() {
            let mut best_crate: Option<(&CrateInfo, f64)> = None;
            for cr in &crates {
                let (ccx, ccy) = self.maze.cell_of(cr.x, cr.y);
                // Skip if teammate claimed this crate via team_msgs
                if self.team_claimed_crates.iter().any(|&(tx, ty, _)| tx == ccx && ty == ccy) {
                    continue;
                }
                let cd = dist_map[ccy * self.maze.w + ccx];
                if cd >= 999 {
                    continue;
                }
                // Even with chat off, let a strictly closer teammate take the crate
                let ally_much_closer = allies.iter().any(|al| {
                    (al.x - cr.x).hypot(al.y - cr.y) + 1.2 * scale < (mx - cr.x).hypot(my - cr.y)
                });
                if ally_much_closer {
                    continue;
                }
                let score = cd as f64 + (cr.x - mx).hypot(cr.y - my) / scale * 0.3
                    - if cr.landed { 0.3 } else { 0.0 };
                let threshold = if weapon == "bullet" {
                    let base = if is_ffa_multi { 6.5 } else { 5.2 };
                    (enemy_maze_dist as f64 * 1.2 + 2.5).max(base)
                } else {
                    2.6
                };
                if (cd as f64) <= threshold && best_crate.map_or(true, |bc| score < bc.1) {
                    best_crate = Some((cr, score));
                }
            }
            if let Some((cr, _)) = best_crate {
                nav_target = (cr.x, cr.y);
                going_for_crate = true;
                let (ccx, ccy) = self.maze.cell_of(cr.x, cr.y);
                if say_cand.is_none() && (cr.x - mx).hypot(cr.y - my) > 0.8 * scale {
                    say_cand = Some((format!("我去抢({},{})箱子", ccx, ccy), false));
                }
            }
        }

        // Team pincer / flanking: when we have a numbers advantage (or ally is already pushing the same enemy),
        // the higher-ID teammate picks an alternate adjacent cell around the enemy to trap them!
        if !going_for_crate && !allies.is_empty() && enemy_euclid > 1.3 * scale {
            let lower_ally_pushing = allies.iter().any(|a| {
                a.id < my_id && (a.x - best_enemy.x).hypot(a.y - best_enemy.y) < enemy_euclid + 1.5 * scale
            });
            if lower_ally_pushing {
                let m = self.maze.open[ecy * self.maze.w + ecx];
                let adj = [
                    (m & 1 != 0 && ecy > 0).then(|| (ecx, ecy - 1)),
                    (m & 2 != 0 && ecx + 1 < self.maze.w).then(|| (ecx + 1, ecy)),
                    (m & 4 != 0 && ecy + 1 < self.maze.h).then(|| (ecx, ecy + 1)),
                    (m & 8 != 0 && ecx > 0).then(|| (ecx - 1, ecy)),
                ];
                let mut best_flank: Option<((f64, f64), f64)> = None;
                for (fx, fy) in adj.into_iter().flatten() {
                    let (wx, wy) = self.maze.cell_center(fx, fy);
                    // Prefer an adjacent cell that is FAR from our teammates and reachable for us
                    let min_ally_d = allies.iter()
                        .map(|a| (a.x - wx).hypot(a.y - wy))
                        .fold(f64::INFINITY, f64::min);
                    let my_d = dist_map[fy * self.maze.w + fx] as f64;
                    if my_d < 99.0 && min_ally_d > 1.1 * scale {
                        let sc = my_d - (min_ally_d / scale) * 0.8;
                        if best_flank.map_or(true, |bf| sc < bf.1) {
                            best_flank = Some(((wx, wy), sc));
                        }
                    }
                }
                if let Some((pt, _)) = best_flank {
                    nav_target = pt;
                    flanking = true;
                    if say_cand.is_none() && tick % 70 == 10 {
                        say_cand = Some((format!("我绕侧翼包抄{}号", best_enemy.id), false));
                    }
                }
            }
        }

        // In team mode, avoid hugging right on top of a teammate (prevents blocking shots & double-kills)
        if !going_for_crate && !allies.is_empty() {
            if let Some(near_ally) = allies.iter().find(|a| (a.x - mx).hypot(a.y - my) < 0.95 * scale) {
                let away_x = mx - near_ally.x;
                let away_y = my - near_ally.y;
                let d = away_x.hypot(away_y).max(1.0);
                let cand_x = mx + away_x / d * 0.8 * scale;
                let cand_y = my + away_y / d * 0.8 * scale;
                if !self.maze.point_hits_wall(cand_x, cand_y) && enemy_euclid > 1.4 * scale {
                    nav_target = (cand_x, cand_y);
                }
            }
        }

        // Anti-stuck tracking
        self.pos_history.push_back((mx, my));
        if self.pos_history.len() > 22 {
            self.pos_history.pop_front();
        }
        if !control_locked && self.unstuck_ticks == 0 && self.pos_history.len() == 22 {
            let (ox, oy) = self.pos_history[0];
            if (mx - ox).hypot(my - oy) < 0.14 * scale && enemy_euclid > 1.3 * scale {
                self.unstuck_ticks = 8;
                self.unstuck_dir = -self.unstuck_dir;
            }
        }

        // ==================== 6. Weapon Aiming & Fire Decision ====================
        let mut want_fire = frag_detonate;
        let mut hold_fire = false;
        let mut aim_override_angle: Option<f64> = None;
        let mut thought_str = if going_for_crate {
            "抢道具箱"
        } else if flanking {
            "侧翼包抄"
        } else {
            "追击敌人"
        };

        // Check if we're currently in imminent danger (affects locking weapons like death_ray / remote)
        let current_danger = self.eval_static_danger(mx, my, mang, my_shield_left, &timeline, &lasers, &death_rays, 16);

        if !frag_detonate && !control_locked {
            match weapon {
                "death_ray" => {
                    // Death ray passes through ALL inner walls and curves slightly toward nearest live tank ahead!
                    // Find best enemy to snipe (no ally in corridor!)
                    let mut best_dr: Option<(usize, f64, f64)> = None;
                    for e in &enemies {
                        let ea = vec_to_angle(e.x - mx, e.y - my);
                        let diff = angle_diff(mang, ea).abs();
                        // Check no ally near the beam line
                        let ally_in_way = allies.iter().any(|a| {
                            let ad = (a.x - mx).hypot(a.y - my);
                            let aa = vec_to_angle(a.x - mx, a.y - my);
                            ad < 12.0 * scale && angle_diff(ea, aa).abs() < 16.0
                        });
                        if !ally_in_way {
                            if best_dr.map_or(true, |b| diff < b.2) {
                                best_dr = Some((e.id, ea, diff));
                            }
                        }
                    }
                    if let Some((_eid, ea, diff)) = best_dr {
                        aim_override_angle = Some(ea);
                        thought_str = "死光锁定";
                        if diff < 7.5 && current_danger == 0 {
                            want_fire = true;
                            say_cand = Some(("放死光了，快让开".to_string(), true));
                        }
                    }
                }
                "laser" => {
                    // Check current angle AND ±10°, ±20°, ±30° for full 560-unit bank-shot laser kill!
                    let cur_trace = self.maze.trace_laser(mx, my, mang, my_id, my_team, &tanks);
                    if cur_trace.hit_enemy.is_some() && !cur_trace.hit_self && !cur_trace.hit_ally {
                        want_fire = true;
                        thought_str = "激光狙击";
                        say_cand = Some(("激光发射，别挡线".to_string(), true));
                    } else {
                        // Scan nearby angles for a clean bank-shot laser
                        let mut best_ang: Option<(f64, f64)> = None;
                        for &delta in &[-10.0, 10.0, -20.0, 20.0, -30.0, 30.0, -40.0, 40.0] {
                            let ca = (mang + delta).rem_euclid(360.0);
                            let tr = self.maze.trace_laser(mx, my, ca, my_id, my_team, &tanks);
                            if tr.hit_enemy.is_some() && !tr.hit_self && !tr.hit_ally {
                                let score = delta.abs() + tr.dist_units * 0.04;
                                if best_ang.map_or(true, |b| score < b.1) {
                                    best_ang = Some((ca, score));
                                }
                            }
                        }
                        if let Some((ca, _)) = best_ang {
                            aim_override_angle = Some(ca);
                            thought_str = "激光瞄准";
                        }
                    }
                }
                "gatling" => {
                    // Hold fire to warm up and spray; avoid point-blank walls and teammates!
                    let (fdx, fdy) = angle_to_dir(mang);
                    let wall_close = self.maze.point_hits_wall(mx + fdx * 0.55 * scale, my + fdy * 0.55 * scale);
                    let ally_in_cone = allies.iter().any(|a| {
                        let d = (a.x - mx).hypot(a.y - my);
                        let aa = vec_to_angle(a.x - mx, a.y - my);
                        d < 4.0 * scale && angle_diff(mang, aa).abs() < 16.0 && self.maze.has_clear_los(mx, my, a.x, a.y)
                    });
                    let has_los = self.maze.has_clear_los(mx, my, best_enemy.x, best_enemy.y);
                    let eang = vec_to_angle(best_enemy.x - mx, best_enemy.y - my);
                    let ediff = angle_diff(mang, eang).abs();
                    if !wall_close && !ally_in_cone {
                        if gatling_active && (has_los || enemy_euclid < 3.5 * scale) {
                            aim_override_angle = Some(eang);
                            hold_fire = true;
                            want_fire = true;
                            thought_str = "加特林扫";
                        } else if has_los && enemy_euclid < 4.5 * scale && ediff < 22.0 {
                            aim_override_angle = Some(eang);
                            hold_fire = true;
                            want_fire = true;
                            thought_str = "加特林扫";
                            say_cand = Some(("加特林扫射，让线".to_string(), false));
                        }
                    }
                }
                "frag" => {
                    // Fire frag if no active frag and we have a safe trajectory toward enemy
                    let has_active_frag = me.get("my_frag").map_or(false, |v| !matches!(v, JsonVal::Null));
                    if !has_active_frag {
                        let tr = self.maze.trace_shot(mx, my, mang, my_id, my_team, &tanks, 48, true);
                        let (fdx, fdy) = angle_to_dir(mang);
                        let clear_front = !self.maze.point_hits_wall(mx + fdx * 0.85 * scale, my + fdy * 0.85 * scale);
                        let safe_self = tr.hit_self_tick.map_or(true, |t| t > 42);
                        if tr.hit_enemy.is_some() && safe_self && tr.hit_ally_tick.is_none() && clear_front && enemy_euclid > 0.9 * scale {
                            want_fire = true;
                            thought_str = "发射破片";
                        } else {
                            let eang = vec_to_angle(best_enemy.x - mx, best_enemy.y - my);
                            if self.maze.has_clear_los(mx, my, best_enemy.x, best_enemy.y)
                                && enemy_euclid > 1.15 * scale
                                && enemy_euclid < 4.8 * scale
                                && clear_front
                            {
                                aim_override_angle = Some(eang);
                                if angle_diff(mang, eang).abs() < 10.0 && safe_self && tr.hit_ally_tick.is_none() {
                                    want_fire = true;
                                    thought_str = "发射破片";
                                }
                            } else {
                                // Scan for 1-bounce frag bank shot into enemy's room
                                for &delta in &[-10.0, 10.0, -20.0, 20.0, -30.0, 30.0] {
                                    let ca = (mang + delta).rem_euclid(360.0);
                                    let ctr = self.maze.trace_shot(mx, my, ca, my_id, my_team, &tanks, 45, true);
                                    if ctr.hit_enemy.is_some() && ctr.hit_self_tick.map_or(true, |t| t > 42) && ctr.hit_ally_tick.is_none() {
                                        aim_override_angle = Some(ca);
                                        thought_str = "破片瞄准";
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                "homing" => {
                    // Simulate 50-tick startup! Only fire when homing activates strictly closer (by maze dist) to an enemy than to us!
                    let eval_homing_ang = |ang: f64| -> Option<f64> {
                        let (hx, hy, direct_hit) = self.maze.trace_homing_startup(mx, my, ang, my_id, my_team, &tanks)?;
                        if direct_hit {
                            return Some(-100.0);
                        }
                        let hmap = self.maze.bfs_dist_map(hx, hy);
                        let (mcx, mcy) = self.maze.cell_of(mx, my);
                        let my_d = hmap[mcy * self.maze.w + mcx];
                        let mut min_e_d = usize::MAX;
                        for e in &enemies {
                            let (ex, ey) = self.maze.cell_of(e.x, e.y);
                            min_e_d = min_e_d.min(hmap[ey * self.maze.w + ex]);
                        }
                        let mut min_a_d = usize::MAX;
                        for a in &allies {
                            let (ax, ay) = self.maze.cell_of(a.x, a.y);
                            min_a_d = min_a_d.min(hmap[ay * self.maze.w + ax]);
                        }
                        if min_e_d < my_d && min_e_d < min_a_d {
                            Some(min_e_d as f64 - (my_d as f64) * 0.5)
                        } else {
                            None
                        }
                    };
                    if eval_homing_ang(mang).is_some() {
                        want_fire = true;
                        thought_str = "发射追踪";
                    } else {
                        let mut best_ha: Option<(f64, f64)> = None;
                        for &delta in &[-10.0, 10.0, -20.0, 20.0, -30.0, 30.0, -40.0, 40.0] {
                            let ca = (mang + delta).rem_euclid(360.0);
                            if let Some(sc) = eval_homing_ang(ca) {
                                let total = sc + delta.abs() * 0.05;
                                if best_ha.map_or(true, |b| total < b.1) {
                                    best_ha = Some((ca, total));
                                }
                            }
                        }
                        if let Some((ca, _)) = best_ha {
                            aim_override_angle = Some(ca);
                            thought_str = "瞄准追踪";
                        }
                    }
                }
                "remote" => {
                    // Launch RC missile from safe spot, OR point-blank if enemy is right in front of us!
                    let (fdx, fdy) = angle_to_dir(mang);
                    let clear_front = !self.maze.point_hits_wall(mx + fdx * 0.72 * scale, my + fdy * 0.72 * scale);
                    let eang = vec_to_angle(best_enemy.x - mx, best_enemy.y - my);
                    let has_los = self.maze.has_clear_los(mx, my, best_enemy.x, best_enemy.y);
                    if has_los && enemy_euclid < 1.5 * scale {
                        aim_override_angle = Some(eang);
                        thought_str = "近距遥控";
                        if angle_diff(mang, eang).abs() < 12.0 && clear_front {
                            want_fire = true;
                        }
                    } else if current_danger == 0 {
                        let (_, (wx, wy)) = self.maze.bfs_route(mx, my, best_enemy.x, best_enemy.y);
                        let route_ang = vec_to_angle(wx - mx, wy - my);
                        aim_override_angle = Some(route_ang);
                        thought_str = "准备遥控";
                        if clear_front && angle_diff(mang, route_ang).abs() < 18.0 {
                            want_fire = true;
                            thought_str = "发射遥控";
                            say_cand = Some(("发射遥控，掩护我".to_string(), false));
                        }
                    }
                }
                "mine" => {
                    // Drop mines smartly in choke points, NEVER when standing still or boxed in, then immediately move away!
                    if mines_left > 0 {
                        let ally_too_close = allies.iter().any(|a| (a.x - mx).hypot(a.y - my) < 1.1 * scale);
                        let mine_already_here = self.known_mines.iter().any(|m| (m.x - mx).hypot(m.y - my) < 1.05 * scale);
                        let (mcx, mcy) = self.maze.cell_of(mx, my);
                        let exits = self.maze.open[mcy * self.maze.w + mcx].count_ones();
                        // Only drop in cells with >= 2 exits so we never trap ourselves in a dead end!
                        if exits >= 2 && !ally_too_close && !mine_already_here && enemy_euclid > 1.2 * scale && enemy_euclid < 4.5 * scale {
                            want_fire = true;
                            thought_str = "埋雷封路";
                            say_cand = Some((format!("小心({},{})有地雷", mcx, mcy), false));
                        }
                    }
                }
                _ => {
                    // Normal bullet (and possibly El Toro!)
                    if has_el_toro {
                        let eang = vec_to_angle(best_enemy.x - mx, best_enemy.y - my);
                        let ediff = angle_diff(mang, eang).abs();
                        let clear = self.maze.has_thick_los(mx, my, best_enemy.x, best_enemy.y);
                        let ally_in_path = allies.iter().any(|a| {
                            let d = (a.x - mx).hypot(a.y - my);
                            d < enemy_euclid && dist_point_to_seg(a.x, a.y, mx, my, best_enemy.x, best_enemy.y) < 0.45 * scale
                        });
                        if clear && !ally_in_path && enemy_euclid < 2.6 * scale && ediff < 12.0 {
                            want_fire = true;
                            thought_str = "蛮牛冲锋";
                        }
                    }

                    if !want_fire && live_bullets < max_bullets {
                        // 1. Check exact current angle (both lead and static)
                        let tr_lead = self.maze.trace_shot(mx, my, mang, my_id, my_team, &tanks, 55, true);
                        let tr_stat = self.maze.trace_shot(mx, my, mang, my_id, my_team, &tanks, 55, false);

                        // Also check if shot would bounce back into our own face if enemy dodges!
                        let self_safe_bounce = {
                            let tr_only_self = self.maze.trace_shot(mx, my, mang, my_id, my_team, &[tanks.iter().find(|t| t.id == my_id).unwrap().clone()], 36, false);
                            tr_only_self.hit_self_tick.map_or(true, |t| t > 32)
                        };

                        let safe_lead = tr_lead.hit_self_tick.map_or(true, |t| t > 44) && tr_lead.hit_ally_tick.is_none() && (self_safe_bounce || tr_lead.enemy_tick <= 10);
                        let safe_stat = tr_stat.hit_self_tick.map_or(true, |t| t > 44) && tr_stat.hit_ally_tick.is_none() && (self_safe_bounce || tr_stat.enemy_tick <= 10);

                        let good_hit = (tr_lead.hit_enemy.is_some() && safe_lead && tr_lead.enemy_tick <= 50)
                            || (tr_stat.hit_enemy.is_some() && safe_stat && tr_stat.enemy_tick <= 50);

                        let max_allowed = if tr_lead.bounces == 0 || tr_stat.bounces == 0 {
                            max_bullets
                        } else {
                            (max_bullets - 1).max(2)
                        };

                        if good_hit && live_bullets < max_allowed {
                            want_fire = true;
                            thought_str = if tr_lead.bounces > 0 && tr_stat.bounces > 0 { "预判反弹" } else { "精准射击" };
                        } else if !going_for_crate {
                            // 2. Scan nearby angles (±10°..±60°) for a quick bank-shot or lead-shot kill!
                            let mut best_shot_ang: Option<(f64, f64)> = None;
                            for &delta in &[-10.0, 10.0, -20.0, 20.0, -30.0, 30.0, -40.0, 40.0, -50.0, 50.0, -60.0, 60.0] {
                                let ca = (mang + delta).rem_euclid(360.0);
                                let tr = self.maze.trace_shot(mx, my, ca, my_id, my_team, &tanks, 50, true);
                                if tr.hit_enemy.is_some()
                                    && tr.hit_self_tick.map_or(true, |t| t > 44)
                                    && tr.hit_ally_tick.is_none()
                                {
                                    let sc = delta.abs() * 0.75 + tr.enemy_tick as f64 + tr.bounces as f64 * 5.0;
                                    if best_shot_ang.map_or(true, |b| sc < b.1) {
                                        best_shot_ang = Some((ca, sc));
                                    }
                                }
                            }
                            if let Some((ca, _)) = best_shot_ang {
                                aim_override_angle = Some(ca);
                                thought_str = "瞄准反弹";
                            }
                        }
                    }
                }
            }
        }

        // Avoid blindly driving into enemy's face when we already have LOS (unless using el_toro)
        if !going_for_crate && !has_el_toro && enemy_euclid < 1.15 * scale
            && self.maze.has_clear_los(mx, my, best_enemy.x, best_enemy.y)
        {
            let eang = vec_to_angle(best_enemy.x - mx, best_enemy.y - my);
            if aim_override_angle.is_none() {
                aim_override_angle = Some(eang);
            }
        }

        // ==================== 7. Choose Best Movement Action ====================
        let (_, wp) = self.maze.bfs_route(mx, my, nav_target.0, nav_target.1);
        let (mut f, mut b, mut l, mut r, dodging) = if self.unstuck_ticks > 0 && current_danger == 0 {
            self.unstuck_ticks -= 1;
            (false, true, self.unstuck_dir < 0, self.unstuck_dir > 0, false)
        } else {
            self.choose_best_move(
                mx, my, mang, weapon, my_shield_left,
                &timeline, &lasers, &aimers, &death_rays, &tanks, my_id, my_team,
                wp, aim_override_angle, going_for_crate,
            )
        };

        // ==================== 8. Exact Post-Movement Fire Verification ====================
        // Engine executes movement BEFORE firing on the same tick!
        // Verify that our shot at the post-movement pose (nx, ny, nang) is still accurate & safe.
        if want_fire && !frag_detonate && !control_locked && !hold_fire {
            let (nx, ny, nang) = self.maze.sim_tank_tick(mx, my, mang, f, b, l, r, weapon);
            let post_ok = match weapon {
                "laser" => {
                    let tr = self.maze.trace_laser(nx, ny, nang, my_id, my_team, &tanks);
                    tr.hit_enemy.is_some() && !tr.hit_self && !tr.hit_ally
                }
                "bullet" if !has_el_toro => {
                    let tr_l = self.maze.trace_shot(nx, ny, nang, my_id, my_team, &tanks, 55, true);
                    let tr_s = self.maze.trace_shot(nx, ny, nang, my_id, my_team, &tanks, 55, false);
                    let self_tk = tanks.iter().find(|t| t.id == my_id).cloned();
                    let self_bounce_ok = self_tk.map_or(true, |mut st| {
                        st.x = nx; st.y = ny; st.angle = nang;
                        self.maze.trace_shot(nx, ny, nang, my_id, my_team, &[st], 36, false)
                            .hit_self_tick.map_or(true, |t| t > 32)
                    });
                    let ok_l = tr_l.hit_enemy.is_some() && tr_l.hit_self_tick.map_or(true, |t| t > 44)
                        && tr_l.hit_ally_tick.is_none() && (self_bounce_ok || tr_l.enemy_tick <= 10);
                    let ok_s = tr_s.hit_enemy.is_some() && tr_s.hit_self_tick.map_or(true, |t| t > 44)
                        && tr_s.hit_ally_tick.is_none() && (self_bounce_ok || tr_s.enemy_tick <= 10);
                    ok_l || ok_s
                }
                "frag" => {
                    let tr = self.maze.trace_shot(nx, ny, nang, my_id, my_team, &tanks, 48, true);
                    let (fdx, fdy) = angle_to_dir(nang);
                    let clear = !self.maze.point_hits_wall(nx + fdx * 0.8 * scale, ny + fdy * 0.8 * scale);
                    clear && tr.hit_self_tick.map_or(true, |t| t > 40) && tr.hit_ally_tick.is_none()
                }
                "homing" => {
                    self.maze.trace_homing_startup(nx, ny, nang, my_id, my_team, &tanks).is_some()
                }
                _ => true,
            };

            if !post_ok {
                // If turning/moving ruined a valid shot at (mx, my, mang) and standing still is safe, hold still and shoot!
                if !dodging && current_danger == 0 && (l || r || f || b) {
                    let (sx, sy, sang) = self.maze.sim_tank_tick(mx, my, mang, false, false, false, false, weapon);
                    let still_ok = match weapon {
                        "laser" => {
                            let tr = self.maze.trace_laser(sx, sy, sang, my_id, my_team, &tanks);
                            tr.hit_enemy.is_some() && !tr.hit_self && !tr.hit_ally
                        }
                        "bullet" if !has_el_toro => {
                            let tr_l = self.maze.trace_shot(sx, sy, sang, my_id, my_team, &tanks, 55, true);
                            let tr_s = self.maze.trace_shot(sx, sy, sang, my_id, my_team, &tanks, 55, false);
                            (tr_l.hit_enemy.is_some() && tr_l.hit_self_tick.map_or(true, |t| t > 44) && tr_l.hit_ally_tick.is_none())
                                || (tr_s.hit_enemy.is_some() && tr_s.hit_self_tick.map_or(true, |t| t > 44) && tr_s.hit_ally_tick.is_none())
                        }
                        _ => false,
                    };
                    if still_ok {
                        f = false; b = false; l = false; r = false;
                    } else {
                        want_fire = false;
                    }
                } else {
                    want_fire = false;
                }
            }
        }

        if dodging {
            thought_str = "躲避弹幕";
        }

        // Team focus callout at start or when switching target
        if say_cand.is_none() && my_team.is_some() && (tick == 0 || tick % 120 == 15) {
            say_cand = Some((format!("我盯{}号，准备集火", best_enemy.id), false));
        }
        // Warn teammates about newly spotted enemy mines
        if say_cand.is_none() && my_team.is_some() {
            if let Some(m) = self.known_mines.iter().find(|m| m.owner != my_id && m.seen_tick == tick && tick > 2) {
                let (mcx, mcy) = self.maze.cell_of(m.x, m.y);
                say_cand = Some((format!("小心({},{})有敌雷", mcx, mcy), false));
            }
        }

        // Rising edge logic for fire
        let fire = if hold_fire {
            want_fire
        } else {
            want_fire && !self.prev_fire
        };
        self.prev_fire = fire;

        let thought = self.emit_thought(tick, thought_str);
        let say = match say_cand {
            Some((txt, urg)) => self.emit_say(tick, my_team, Some(txt), urg),
            None => None,
        };

        (f, b, l, r, fire, thought, say)
    }

    /// Quick check if staying at current pose gets hit within `horizon` ticks
    fn eval_static_danger(
        &self,
        x: f64,
        y: f64,
        ang: f64,
        my_shield_left: usize,
        timeline: &ThreatTimeline,
        lasers: &[PathInfo],
        death_rays: &[DeathRayInfo],
        horizon: usize,
    ) -> usize {
        for t in 0..horizon.min(HORIZON) {
            for &(bx, by, _owner, is_norm, immune) in &timeline.points[t] {
                if immune {
                    continue;
                }
                if is_norm && my_shield_left > 0 {
                    continue;
                }
                if self.maze.point_hits_tank(bx, by, x, y, ang, 6.0) {
                    return t + 1;
                }
            }
        }
        let tank_r = 45.0 * self.maze.tank_scale;
        for l in lasers {
            for seg in l.points.windows(2) {
                if dist_point_to_seg(x, y, seg[0][0], seg[0][1], seg[1][0], seg[1][1]) < tank_r * 1.4 {
                    return 1;
                }
            }
        }
        for dr in death_rays {
            if dist_point_to_seg(x, y, dr.ox, dr.oy, dr.ex, dr.ey) < tank_r * 1.8 {
                return 1;
            }
        }
        0
    }

    /// Rollout 9 driving actions over HORIZON ticks, balancing survival, mine avoidance, and tactical goal
    #[allow(clippy::too_many_arguments)]
    fn choose_best_move(
        &self,
        mx: f64,
        my: f64,
        mang: f64,
        weapon: &str,
        my_shield_left: usize,
        timeline: &ThreatTimeline,
        lasers: &[PathInfo],
        aimers: &[PathInfo],
        death_rays: &[DeathRayInfo],
        tanks: &[TankInfo],
        my_id: usize,
        my_team: Option<u64>,
        waypoint: (f64, f64),
        aim_override: Option<f64>,
        going_for_crate: bool,
    ) -> (bool, bool, bool, bool, bool) {
        const ACTIONS: [(bool, bool, bool, bool); 9] = [
            (false, false, false, false),
            (true,  false, false, false),
            (true,  false, true,  false),
            (true,  false, false, true),
            (false, true,  false, false),
            (false, true,  true,  false),
            (false, true,  false, true),
            (false, false, true,  false),
            (false, false, false, true),
        ];

        let scale = self.maze.scale;
        let tank_r = 44.0 * self.maze.tank_scale;
        let wp_ang = vec_to_angle(waypoint.0 - mx, waypoint.1 - my);
        let wp_dist = (waypoint.0 - mx).hypot(waypoint.1 - my);
        let desired_ang = aim_override.unwrap_or(wp_ang);

        let mut best_score = f64::NEG_INFINITY;
        let mut best_act = ACTIONS[0];
        let mut stay_hit = false;

        for (idx, &(f, b, l, r)) in ACTIONS.iter().enumerate() {
            let mut x = mx;
            let mut y = my;
            let mut ang = mang;

            let mut hit_tick: Option<usize> = None;
            let mut min_threat_dist = 9999.0f64;
            let mut beam_penalty = 0.0f64;
            let mut mine_penalty = 0.0f64;

            let mut t1_ang = mang;
            let mut t4_x = mx;
            let mut t4_y = my;

            for t in 0..HORIZON {
                // Hold the action for first 8 ticks, then straighten out (keep fwd/back)
                let (sf, sb, sl, sr) = if t < 8 { (f, b, l, r) } else { (f, b, false, false) };
                let (nx, ny, nang) = self.maze.sim_tank_tick(x, y, ang, sf, sb, sl, sr, weapon);
                x = nx;
                y = ny;
                ang = nang;
                if t == 0 {
                    t1_ang = ang;
                }
                if t == 3 {
                    t4_x = x;
                    t4_y = y;
                }

                // Check bullets & projectiles
                for &(bx, by, _owner, is_norm, immune) in &timeline.points[t] {
                    if immune {
                        continue;
                    }
                    let d = (bx - x).hypot(by - y);
                    if is_norm && my_shield_left > 0 {
                        if d < 36.0 * self.maze.unit && t < 12 {
                            beam_penalty += 25.0 / (t as f64 + 1.0);
                        }
                        continue;
                    }
                    if d < min_threat_dist && t < 16 {
                        min_threat_dist = d;
                    }
                    if hit_tick.is_none() && self.maze.point_hits_tank(bx, by, x, y, ang, 4.5) {
                        hit_tick = Some(t + 1);
                    }
                }

                // Check ALL known mines (even while deadly_delay > 0, so we immediately walk away from our own mines!)
                if t < 14 {
                    for m in &self.known_mines {
                        let md = (m.x - x).hypot(m.y - y);
                        let danger_r = if m.countdown {
                            1.35 * scale
                        } else if m.deadly_delay > 0 {
                            0.62 * scale // Move away from newly dropped mine!
                        } else {
                            m.trigger_radius + 48.0 * self.maze.tank_scale
                        };
                        if md < danger_r {
                            let weight = if m.deadly_delay > 0 { 1200.0 } else { 3200.0 };
                            mine_penalty += (danger_r - md) / scale * weight / (t as f64 + 1.0);
                        }
                    }
                }

                // Check active lasers & enemy aimers & death rays (first 10 ticks)
                if t < 10 {
                    for ls in lasers {
                        for seg in ls.points.windows(2) {
                            let d = dist_point_to_seg(x, y, seg[0][0], seg[0][1], seg[1][0], seg[1][1]);
                            if d < tank_r * 1.45 {
                                beam_penalty += 15000.0 / (t as f64 + 1.0);
                            }
                        }
                    }
                    for am in aimers {
                        if am.owner == my_id {
                            continue;
                        }
                        for seg in am.points.windows(2) {
                            let d = dist_point_to_seg(x, y, seg[0][0], seg[0][1], seg[1][0], seg[1][1]);
                            if d < tank_r * 1.4 {
                                beam_penalty += 1800.0 / (t as f64 + 1.0);
                            }
                        }
                    }
                    for dr in death_rays {
                        if dr.owner == my_id {
                            continue;
                        }
                        let d = dist_point_to_seg(x, y, dr.ox, dr.oy, dr.ex, dr.ey);
                        if d < tank_r * 2.1 {
                            beam_penalty += 22000.0 / (t as f64 + 1.0);
                        }
                    }
                    // Enemy charging El Toro, aiming laser, or aiming straight at us at close/mid range
                    for tk in tanks {
                        if !tk.alive || tk.id == my_id {
                            continue;
                        }
                        if my_team.is_some() && tk.team == my_team {
                            // If a teammate warned about special weapon fire, stay out of their front line
                            if t == 2 && self.team_fire_warn_until > 0 {
                                let (tdx, tdy) = angle_to_dir(tk.angle);
                                let d = dist_point_to_seg(x, y, tk.x, tk.y, tk.x + tdx * 4.0 * scale, tk.y + tdy * 4.0 * scale);
                                if d < tank_r * 1.6 {
                                    beam_penalty += 220.0;
                                }
                            }
                            continue;
                        }
                        let (tdx, tdy) = angle_to_dir(tk.angle);
                        if tk.el_toro_phase.is_some() {
                            let d = dist_point_to_seg(x, y, tk.x, tk.y, tk.x + tdx * 2.5 * scale, tk.y + tdy * 2.5 * scale);
                            if d < tank_r * 1.8 {
                                beam_penalty += 4000.0 / (t as f64 + 1.0);
                            }
                        } else if t == 2 && tk.weapon == "laser" && (tk.x - x).hypot(tk.y - y) < 5.5 * scale {
                            // Enemy holding laser: penalize standing on their direct firing line even beyond 200-unit aimer
                            let d = dist_point_to_seg(x, y, tk.x, tk.y, tk.x + tdx * 5.5 * scale, tk.y + tdy * 5.5 * scale);
                            if d < tank_r * 1.4 && self.maze.has_clear_los(tk.x, tk.y, x, y) {
                                beam_penalty += 900.0;
                            }
                        } else if t == 3 && (tk.x - x).hypot(tk.y - y) < 3.0 * scale {
                            // Mild penalty for sitting directly in front of enemy's barrel
                            let d = dist_point_to_seg(x, y, tk.x, tk.y, tk.x + tdx * 3.0 * scale, tk.y + tdy * 3.0 * scale);
                            if d < tank_r * 1.15 && self.maze.has_clear_los(tk.x, tk.y, x, y) {
                                beam_penalty += 55.0;
                            }
                        }
                    }
                }
            }

            if idx == 0 && (hit_tick.is_some() || beam_penalty > 500.0 || mine_penalty > 500.0) {
                stay_hit = true;
            }

            let mut score = 0.0;
            if let Some(ht) = hit_tick {
                score -= 220_000.0 / (ht as f64);
            }
            score -= beam_penalty;
            score -= mine_penalty;

            // Clearance bonus when bullets are nearby
            if min_threat_dist < 1.3 * scale {
                score += (min_threat_dist / scale) * 700.0;
            }

            // Evaluate 1-tick angle improvement (fixes 50-degree overshoot bug!)
            let ang_err_1 = angle_diff(t1_ang, desired_ang).abs();
            let cur_ang_err = angle_diff(mang, desired_ang).abs();
            let ang_gain = cur_ang_err - ang_err_1;

            if aim_override.is_some() {
                // Crisp aiming without shivering!
                if cur_ang_err <= 6.0 {
                    // Already aligned within half a turn step: don't oscillate L/R!
                    if !l && !r {
                        score += 28.0;
                    } else {
                        score -= 12.0;
                    }
                } else {
                    score += ang_gain * 18.0 - ang_err_1 * 0.5;
                }
                // Still reward gentle progress toward waypoint if far, so we don't freeze forever
                let new_dist = (waypoint.0 - t4_x).hypot(waypoint.1 - t4_y);
                let progress = (wp_dist - new_dist) / scale;
                score += progress * 35.0;
                if b {
                    score -= 8.0;
                }
            } else {
                // Navigation toward waypoint (measured at t=4)
                let new_dist = (waypoint.0 - t4_x).hypot(waypoint.1 - t4_y);
                let progress = (wp_dist - new_dist) / scale;
                score += progress * if going_for_crate { 320.0 } else { 220.0 };
                if cur_ang_err <= 6.0 && !l && !r {
                    score += 12.0;
                } else {
                    score += ang_gain * 7.5 - ang_err_1 * 0.3;
                }
                if f {
                    score += 10.0; // Prefer driving forward (4.0 u/t) over reversing (2.5 u/t)
                }
            }

            // Penalize futile movement (pressing fwd/back while completely blocked by wall)
            if (f || b) && (t4_x - mx).hypot(t4_y - my) < 0.03 * scale {
                score -= 35.0;
            }

            if idx == 0 && aim_override.is_none() && wp_dist > 0.4 * scale {
                score -= 12.0;
            }

            if score > best_score {
                best_score = score;
                best_act = (f, b, l, r);
            }
        }

        (best_act.0, best_act.1, best_act.2, best_act.3, stay_hit)
    }
}

fn parse_paren_coords(s: &str) -> Option<(usize, usize)> {
    let l = s.find('(')?;
    let r = s[l + 1..].find(')')? + l + 1;
    let inner = &s[l + 1..r];
    let mut parts = inner.split(',');
    let x = parts.next()?.trim().parse::<usize>().ok()?;
    let y = parts.next()?.trim().parse::<usize>().ok()?;
    Some((x, y))
}

// ==================== Main Loop ====================

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut line = String::with_capacity(16384);
    let mut bot = BotState::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains("\"type\":\"end\"") || trimmed.contains("\"type\": \"end\"") {
            break;
        }
        let mut p = JsonParser::new(trimmed);
        let Some(root) = p.parse_val() else {
            continue;
        };
        if root.get("type").and_then(|v| v.as_str()) == Some("end") {
            break;
        }
        let round = root.get("round").and_then(|v| v.as_u64()).unwrap_or(1);
        let tick = root.get("tick").and_then(|v| v.as_u64()).unwrap_or(0);
        let (f, b, l, r, fire, thought, say) = bot.decide(&root);

        let _ = write!(
            writer,
            "{{\"round\":{},\"tick\":{},\"forward\":{},\"backward\":{},\"left\":{},\"right\":{},\"fire\":{}",
            round, tick, f, b, l, r, fire
        );
        if let Some(t) = thought {
            let _ = write!(writer, ",\"thought\":{}", escape_json_str(&t));
        }
        if let Some(s) = say {
            let _ = write!(writer, ",\"say\":{}", escape_json_str(&s));
        }
        if writer.write_all(b"}\n").is_err() || writer.flush().is_err() {
            break;
        }
    }
}
