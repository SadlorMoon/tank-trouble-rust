#!/usr/bin/env python3
"""Heuristic tank bot for Pure 4399 v4.0 (Bot SDK v1)."""
import json, math, sys
from collections import deque

# ---------- geometry helpers ----------
def norm_angle(a):
    return (a + 180.0) % 360.0 - 180.0

def goal_angle(dx, dy):
    # 0 = north (0,-1), clockwise positive
    return math.degrees(math.atan2(dx, -dy)) % 360.0

def dir_vec(a):
    r = math.radians(a)
    return math.sin(r), -math.cos(r)

class MazeInfo:
    def __init__(self, maze):
        self.w = int(maze.get("width", 3))
        self.h = int(maze.get("height", 3))
        self.S = float(maze.get("scale") or min(692.0 / (self.w + 0.125), 400.0 / (self.h + 0.125)))
        self.hw = float(maze.get("wall_thickness", 2.0 * math.floor(self.S / 16.0))) * 0.5
        walls = maze.get("walls") or []
        self.rects = []
        for seg in walls:
            if not isinstance(seg, (list, tuple)) or len(seg) < 4:
                continue
            x1, y1, x2, y2 = float(seg[0]), float(seg[1]), float(seg[2]), float(seg[3])
            if x1 > x2: x1, x2 = x2, x1
            if y1 > y2: y1, y2 = y2, y1
            self.rects.append((x1 - self.hw, y1 - self.hw, x2 + self.hw, y2 + self.hw))
        # grid edge walls
        self.vwall = set()
        self.hwall = set()
        S = self.S
        for seg in walls:
            if not isinstance(seg, (list, tuple)) or len(seg) < 4:
                continue
            x1, y1, x2, y2 = float(seg[0]), float(seg[1]), float(seg[2]), float(seg[3])
            if abs(x1 - x2) < S * 0.2 and abs(y1 - y2) > S * 0.2:
                k = int(round(x1 / S))
                r0 = int(round(min(y1, y2) / S))
                r1 = int(round(max(y1, y2) / S))
                for r in range(r0, r1):
                    if 0 < k < self.w and 0 <= r < self.h:
                        self.vwall.add((k, r))
            elif abs(y1 - y2) < S * 0.2 and abs(x1 - x2) > S * 0.2:
                k = int(round(y1 / S))
                c0 = int(round(min(x1, x2) / S))
                c1 = int(round(max(x1, x2) / S))
                for c in range(c0, c1):
                    if 0 < k < self.h and 0 <= c < self.w:
                        self.hwall.add((c, k))
        self.W = self.w * self.S
        self.H = self.h * self.S

    def blocked(self, x, y, r):
        if x < r or y < r or x > self.W - r or y > self.H - r:
            return True
        for rx0, ry0, rx1, ry1 in self.rects:
            if x > rx0 - r and x < rx1 + r and y > ry0 - r and y < ry1 + r:
                return True
        return False

    def ray_wall_dist(self, x, y, angle, max_dist=1e9):
        dx, dy = dir_vec(angle)
        best = max_dist
        # boundaries
        if dx > 1e-9:
            t = (self.W - x) / dx
            if 0 <= t < best: best = t
        elif dx < -1e-9:
            t = (0.0 - x) / dx
            if 0 <= t < best: best = t
        if dy > 1e-9:
            t = (self.H - y) / dy
            if 0 <= t < best: best = t
        elif dy < -1e-9:
            t = (0.0 - y) / dy
            if 0 <= t < best: best = t
        for rx0, ry0, rx1, ry1 in self.rects:
            tmin, tmax = 0.0, best
            # x slab
            if abs(dx) < 1e-12:
                if x < rx0 or x > rx1:
                    continue
            else:
                t1 = (rx0 - x) / dx
                t2 = (rx1 - x) / dx
                if t1 > t2: t1, t2 = t2, t1
                if t1 > tmin: tmin = t1
                if t2 < tmax: tmax = t2
                if tmin > tmax: continue
            if abs(dy) < 1e-12:
                if y < ry0 or y > ry1:
                    continue
            else:
                t1 = (ry0 - y) / dy
                t2 = (ry1 - y) / dy
                if t1 > t2: t1, t2 = t2, t1
                if t1 > tmin: tmin = t1
                if t2 < tmax: tmax = t2
                if tmin > tmax: continue
            if tmax >= 0 and tmin < best:
                best = max(0.0, tmin)
        return best

    def los_blocked(self, x0, y0, x1, y1):
        dx, dy = x1 - x0, y1 - y0
        dist = math.hypot(dx, dy)
        if dist < 1e-6:
            return False
        ang = goal_angle(dx, dy)
        return self.ray_wall_dist(x0, y0, ang, dist) < dist - self.S * 0.18

    def cell_of(self, x, y):
        c = int(x // self.S)
        r = int(y // self.S)
        if c < 0: c = 0
        elif c >= self.w: c = self.w - 1
        if r < 0: r = 0
        elif r >= self.h: r = self.h - 1
        return (c, r)

    def center(self, cell):
        return ((cell[0] + 0.5) * self.S, (cell[1] + 0.5) * self.S)

    def next_waypoint(self, x, y, tx, ty):
        start = self.cell_of(x, y)
        goal = self.cell_of(tx, ty)
        if start == goal:
            return tx, ty
        # BFS from start
        q = deque([start])
        prev = {start: None}
        found = False
        while q:
            c = q.popleft()
            if c == goal:
                found = True
                break
            cc, rr = c
            nbrs = []
            if cc > 0 and (cc, rr) not in self.vwall: nbrs.append((cc - 1, rr))
            if cc < self.w - 1 and (cc + 1, rr) not in self.vwall: nbrs.append((cc + 1, rr))
            if rr > 0 and (cc, rr) not in self.hwall: nbrs.append((cc, rr - 1))
            if rr < self.h - 1 and (cc, rr + 1) not in self.hwall: nbrs.append((cc, rr + 1))
            for nb in nbrs:
                if nb not in prev:
                    prev[nb] = c
                    q.append(nb)
        if not found:
            return tx, ty
        path = []
        cur = goal
        while cur is not None:
            path.append(cur)
            cur = prev[cur]
        path.reverse()
        if len(path) < 2:
            return tx, ty
        return self.center(path[1])

# ---------- bot state ----------
maze_info = None
maze_key = None
prev_tick = -1
prev_round = -1
prev_pos = {}
vel = {}
recent_fires = []
fwd_ticks = []
last_fire_out = False
last_thought_tick = -99
last_thought = ""
last_say_tick = -99
last_say_text = ""
last_target_id = None
last_weapon = None
last_crate_target = None
last_crate_say_tick = -99
crate_intent_id = None
aim_cycle = 0
rng_tick = 0
known_mines = []
team_our_teammate = False

def reset_round():
    global prev_tick, prev_pos, vel, recent_fires, fwd_ticks, last_fire_out
    global last_thought_tick, last_thought, last_say_tick, last_say_text, last_target_id
    global last_weapon, last_crate_target, last_crate_say_tick, crate_intent_id, aim_cycle, rng_tick
    global known_mines, team_our_teammate
    prev_tick = -1
    prev_pos = {}
    vel = {}
    recent_fires = []
    fwd_ticks = []
    last_fire_out = False
    last_thought_tick = -99
    last_thought = ""
    last_say_tick = -99
    last_say_text = ""
    last_target_id = None
    last_weapon = None
    last_crate_target = None
    last_crate_say_tick = -99
    crate_intent_id = None
    aim_cycle = 0
    rng_tick = 0
    known_mines = []
    team_our_teammate = False

def point_seg_dist(px, py, ax, ay, bx, by):
    vx, vy = bx - ax, by - ay
    wx, wy = px - ax, py - ay
    L2 = vx * vx + vy * vy
    if L2 < 1e-9:
        return math.hypot(px - ax, py - ay)
    t = (wx * vx + wy * vy) / L2
    if t < 0.0: t = 0.0
    elif t > 1.0: t = 1.0
    return math.hypot(px - (ax + vx * t), py - (ay + vy * t))

def simulate_tank_step(mi, x, y, ang, fwd, back, left, right):
    da = 10.0 * (1 if right else 0) - 10.0 * (1 if left else 0)
    na = (ang + da) % 360.0
    spd = (4.0 if fwd else 0.0) - (2.5 if back else 0.0)
    if spd == 0.0:
        return x, y, na
    dx, dy = dir_vec(na)
    mv = spd * mi.S / 50.0
    nx, ny = x + dx * mv, y + dy * mv
    rad = 0.20 * mi.S
    if mi.blocked(nx, ny, rad):
        # try axis slide, then stay
        if abs(nx - x) > 1e-9 and not mi.blocked(nx, y, rad):
            return nx, y, na
        if abs(ny - y) > 1e-9 and not mi.blocked(x, ny, rad):
            return x, ny, na
        return x, y, na
    return nx, ny, na

def predict_tank_traj(mi, x, y, ang, action, ticks=3):
    left, right, fwd, back = action
    pts = []
    cx, cy, ca = x, y, ang
    for _ in range(ticks):
        cx, cy, ca = simulate_tank_step(mi, cx, cy, ca, fwd, back, left, right)
        pts.append((cx, cy, ca))
    return pts

def trace_bullet_path(mi, bx, by, vx, vy, steps=18):
    """Approximate normal-bullet trajectory with axis-aligned wall reflections."""
    path = []
    x, y = bx, by
    for _ in range(steps):
        nx = x + vx
        ny = y + vy
        if mi.blocked(nx, y, 0.01 * mi.S):
            vx = -vx
            nx = x + vx
        if mi.blocked(nx, ny, 0.01 * mi.S):
            vy = -vy
            ny = y + vy
        if mi.blocked(nx, ny, 0.01 * mi.S):
            nx, ny = x, y
            vx, vy = -vx, -vy
        x, y = nx, ny
        path.append((x, y))
    return path

def trace_laser_segments(mi, x, y, angle, max_len=None):
    """Full reflected laser path (up to 560 units = 11.2*S)."""
    if max_len is None:
        max_len = 11.2 * mi.S
    dx, dy = dir_vec(angle)
    px, py = x, y
    rem = max_len
    segs = []
    for _ in range(14):
        if rem <= 1e-6:
            break
        best_t = rem
        best_axis = -1
        # boundaries
        if dx > 1e-12:
            t = (mi.W - px) / dx
            if 1e-5 < t < best_t:
                best_t, best_axis = t, 0
        elif dx < -1e-12:
            t = (0.0 - px) / dx
            if 1e-5 < t < best_t:
                best_t, best_axis = t, 0
        if dy > 1e-12:
            t = (mi.H - py) / dy
            if 1e-5 < t < best_t:
                best_t, best_axis = t, 1
        elif dy < -1e-12:
            t = (0.0 - py) / dy
            if 1e-5 < t < best_t:
                best_t, best_axis = t, 1
        # wall rectangles
        for rx0, ry0, rx1, ry1 in mi.rects:
            tmin = -1e30
            tmax = 1e30
            ax = -1
            if abs(dx) < 1e-12:
                if px < rx0 or px > rx1:
                    continue
            else:
                t1 = (rx0 - px) / dx
                t2 = (rx1 - px) / dx
                if t1 > t2: t1, t2 = t2, t1
                if t1 > tmin:
                    tmin = t1
                    ax = 0
                if t2 < tmax: tmax = t2
                if tmin > tmax: continue
            if abs(dy) < 1e-12:
                if py < ry0 or py > ry1:
                    continue
            else:
                t1 = (ry0 - py) / dy
                t2 = (ry1 - py) / dy
                if t1 > t2: t1, t2 = t2, t1
                if t1 > tmin:
                    tmin = t1
                    ax = 1
                if t2 < tmax: tmax = t2
                if tmin > tmax: continue
            if tmax < 1e-5 or tmin > best_t or tmin < 1e-5:
                continue
            if tmin < best_t:
                best_t = tmin
                best_axis = ax
        if best_axis < 0:
            segs.append((px, py, px + dx * rem, py + dy * rem))
            break
        hx = px + dx * best_t
        hy = py + dy * best_t
        segs.append((px, py, hx, hy))
        rem -= best_t
        if best_axis == 0:
            dx = -dx
        else:
            dy = -dy
        px = hx + dx * 0.02
        py = hy + dy * 0.02
    return segs

def build_threats(obs, me, mi, my_id, team):
    threats = []  # (positions list, rate)
    S = mi.S
    mx, my = float(me["x"]), float(me["y"])
    # normal bullets with approximate bounce prediction
    for b in obs.get("bullets") or []:
        try:
            bx, by = float(b["x"]), float(b["y"])
            vx, vy = float(b["vx"]), float(b["vy"])
        except Exception:
            continue
        if abs(bx - mx) > 4.8 * S or abs(by - my) > 4.8 * S:
            continue
        path = trace_bullet_path(mi, bx, by, vx, vy, 30)
        start_i = 0
        if b.get("owner") == my_id and int(b.get("ticks_left", 0)) >= 247:
            # fresh own bullet leaving the muzzle; ignore the first few steps
            start_i = 3
        mind = 1e18
        for px, py in path[start_i:]:
            d = math.hypot(px - mx, py - my)
            if d < mind:
                mind = d
        if mind < 0.78 * S:
            threats.append((path, 1.0, start_i, mind))
    for p in obs.get("projectiles") or []:
        try:
            px, py = float(p["x"]), float(p["y"])
            vx, vy = float(p["vx"]), float(p["vy"])
        except Exception:
            continue
        if abs(px - mx) > 4.8 * S or abs(py - my) > 4.8 * S:
            continue
        kind = p.get("kind")
        rate = 1.0
        if kind in ("fragment", "gatling"):
            rate = 0.8
        if kind == "gatling":
            # cheap straight prefilter before bounce trace
            smin = min(math.hypot(px + vx * t - mx, py + vy * t - my) for t in range(1, 17))
            if smin > 2.0 * S:
                continue
            path = trace_bullet_path(mi, px, py, vx, vy, 20)
        else:
            path = [(px + vx * t, py + vy * t) for t in range(1, 21)]
        mind = 1e18
        for qx, qy in path:
            d = math.hypot(qx - mx, qy - my)
            if d < mind:
                mind = d
        if mind < 0.80 * S:
            threats.append((path, rate, 0, mind))
    if len(threats) > 9:
        threats.sort(key=lambda q: q[3])
        threats = threats[:9]
    threats = [(p, r, si) for p, r, si, _md in threats]
    # static danger segments from lasers and death rays
    segs = []
    for l in obs.get("lasers") or []:
        own = l.get("owner") == my_id
        pts = l.get("points") or []
        cum = 0.0
        for i in range(len(pts) - 1):
            try:
                ax, ay = float(pts[i][0]), float(pts[i][1])
                bx, by = float(pts[i + 1][0]), float(pts[i + 1][1])
                slen = math.hypot(bx - ax, by - ay)
                if own and cum + slen < 0.9 * S:
                    cum += slen
                    continue
                segs.append((ax, ay, bx, by))
                cum += slen
            except Exception:
                pass
    for d in obs.get("death_rays") or []:
        if d.get("owner") == my_id:
            continue
        try:
            o = d.get("origin") or [me["x"], me["y"]]
            e = d.get("end") or [me["x"], me["y"]]
            segs.append((float(o[0]), float(o[1]), float(e[0]), float(e[1])))
        except Exception:
            pass
    # visible mines as point dangers
    mines = []
    for m in obs.get("mines") or []:
        try:
            mmx, mmy = float(m["x"]), float(m["y"])
        except Exception:
            continue
        if abs(mmx - mx) < 2.4 * S and abs(mmy - my) < 2.4 * S:
            mines.append((mmx, mmy))
    # enemy el toro running/charging as dynamic danger
    for t in obs.get("tanks") or []:
        if not t.get("alive") or t.get("id") == my_id:
            continue
        if team is not None and t.get("team") == team:
            continue
        eq = t.get("equipment")
        if isinstance(eq, dict) and eq.get("kind") == "el_toro" and eq.get("phase") in ("charge", "running"):
            ex, ey = float(t["x"]), float(t["y"])
            if abs(ex - mx) < 3.5 * S and abs(ey - my) < 3.5 * S:
                # roughly along its facing
                dx, dy = dir_vec(float(t.get("angle", 0)))
                segs.append((ex, ey, ex + dx * 3.0 * S, ey + dy * 3.0 * S))
    return threats, segs, mines

def static_risk_position(px, py, segs, mines, mi):
    S = mi.S
    risk = 0.0
    for ax, ay, bx, by in segs:
        d = point_seg_dist(px, py, ax, ay, bx, by)
        safe = 0.55 * S
        if d < safe:
            extra = safe - d
            risk += 4.0 * extra * extra
    for mx, my in mines:
        d = math.hypot(px - mx, py - my)
        safe = 0.75 * S
        if d < safe:
            extra = safe - d
            risk += 5.0 * extra * extra
    return risk

def choose_dodge_action(mi, x, y, ang, threats, segs, mines, target_goal):
    if not threats and not segs and not mines:
        return None
    S = mi.S
    safe_r = 0.50 * S
    best = None
    best_risk = 1e18
    # candidate controls: (left,right,forward,backward)
    candidates = []
    for turn in (-1, 0, 1):
        for move in (-1, 0, 1):
            candidates.append((turn < 0, turn > 0, move > 0, move < 0))
    for act in candidates:
        pts = predict_tank_traj(mi, x, y, ang, act, 3)
        risk = 0.0
        max_t = min(24, max((len(path) for path, _, _ in threats), default=0))
        for step in range(1, max_t + 1):
            if step <= 3:
                px, py, pa = pts[step - 1]
                weight_mul = 1.0
            else:
                px, py, pa = pts[-1]
                weight_mul = 1.0 / step
            for path, rate, start_i in threats:
                if step - 1 >= len(path) or step - 1 < start_i:
                    continue
                qx, qy = path[step - 1]
                d = math.hypot(qx - px, qy - py)
                if d < safe_r:
                    extra = safe_r - d
                    risk += (9.0 + 12.0 * weight_mul) * rate * extra * extra
        # static beams/mines sampled at next 3 positions; take min risk among paths
        s_risk = 1e18
        for px, py, pa in pts:
            r = static_risk_position(px, py, segs, mines, mi)
            if r < s_risk: s_risk = r
        risk += s_risk
        # prefer maintaining aim slightly
        gd = abs(norm_angle(target_goal - pa))
        risk += gd * 0.00008 * S
        # mild preference to keep moving away from threat center
        if best is None or risk < best_risk - 1e-9:
            best_risk = risk
            best = act
    return best

def human_say(team, tick, target_id, mode, weapon, crate_target, threats_n, prev_fire):
    # return short readable message or None
    if tick == 0:
        return "准备战斗，注意友军火线"
    if weapon in ("laser", "death_ray", "gatling", "frag", "homing", "remote", "mine") and weapon != prev_fire:
        return "拿到" + weapon + "，我来输出"
    if crate_target is not None:
        return "我去捡前面道具，帮我掩护"
    if threats_n > 0:
        return "小心子弹，先躲一下"
    if target_id is not None:
        return f"集火{target_id}号敌人"
    return "保持移动，寻找敌人"

def thought_for(tick, state):
    # <= 8 unicode chars
    s = state[:8]
    return s

# ---------- main loop ----------
def handle(obs):
    global maze_info, maze_key, prev_tick, prev_round, prev_pos, vel, recent_fires, fwd_ticks
    global last_fire_out, last_thought_tick, last_thought, last_say_tick, last_say_text
    global last_target_id, last_weapon, last_crate_target, last_crate_say_tick, crate_intent_id, aim_cycle, rng_tick
    global known_mines, team_our_teammate

    typ = obs.get("type")
    if typ == "end":
        return None
    rnd = obs.get("round", 0)
    tick = int(obs.get("tick", 0))
    if rnd != prev_round or tick == 0:
        if rnd != prev_round:
            reset_round()
        prev_round = rnd

    me = obs.get("me") or {}
    my_id = int(obs.get("my_id", me.get("id", 0)))
    maze = obs.get("maze") or {}
    mk = (maze.get("width"), maze.get("height"), tuple(map(tuple, maze.get("walls") or [])))
    if maze_key != mk:
        maze_info = MazeInfo(maze)
        maze_key = mk
    mi = maze_info

    # update velocities from previous obs
    tanks = obs.get("tanks") or []
    if prev_tick >= 0 and prev_tick == tick - 1:
        for t in tanks:
            tid = t.get("id")
            if tid in prev_pos:
                ox, oy = prev_pos[tid]
                vx, vy = float(t.get("x", ox)) - ox, float(t.get("y", oy)) - oy
                # cap velocity to plausible tank speed
                lim = 0.085 * mi.S
                sp = math.hypot(vx, vy)
                if sp > lim and sp > 1e-9:
                    vx *= lim / sp
                    vy *= lim / sp
                vel[tid] = (vx, vy)
            else:
                vel[tid] = (0.0, 0.0)
    prev_pos = {t.get("id"): (float(t.get("x", 0.0)), float(t.get("y", 0.0))) for t in tanks}
    prev_tick = tick

    def empty_action(thought_text=""):
        action = {"round": obs.get("round"), "tick": obs.get("tick"),
                  "forward": False, "backward": False, "left": False, "right": False,
                  "fire": False}
        if thought_text:
            action["thought"] = thought_text
        return action

    if not me.get("alive"):
        # keep quiet, periodically clear/show thought
        if tick - last_thought_tick >= 10:
            last_thought_tick = tick
            return empty_action("观战中")
        return empty_action("")

    my_team = me.get("team")
    if my_team is None:
        for t in tanks:
            if t.get("id") == my_id:
                my_team = t.get("team")
                break
    if my_team is not None:
        for m in (obs.get("team_msgs") or []):
            if m.get("from") != my_id and str(m.get("text", "")).strip():
                team_our_teammate = True
                break
    all_our_team = (my_team is not None and team_our_teammate)

    alive_tanks = [t for t in tanks if t.get("alive")]
    enemies = []
    teammates = []
    for t in alive_tanks:
        if t.get("id") == my_id:
            continue
        if my_team is not None and t.get("team") == my_team:
            teammates.append(t)
        else:
            enemies.append(t)
    phase = obs.get("phase", "playing")

    # update recent fire/forward histories
    recent_fires = [f for f in recent_fires if tick - f <= 3]
    fwd_ticks = [f for f in fwd_ticks if tick - f <= 3]
    active_fires = [f for f in recent_fires if 0 < tick - f <= 2]
    forward_used_recent = False
    if active_fires:
        for F in active_fires:
            for ft in fwd_ticks:
                if 1 <= ft - F <= 2:
                    forward_used_recent = True
                    break
            if forward_used_recent:
                break
    forward_allowed = not (active_fires and forward_used_recent)

    mx, my = float(me["x"]), float(me["y"])
    mang = float(me.get("angle", 0.0))
    weapon = me.get("weapon") or "bullet"
    equipment = me.get("equipment")
    S = mi.S

    # ---------- choose target ----------
    focus_id = None
    for m in reversed(obs.get("team_msgs") or []):
        txt = str(m.get("text", ""))
        pos_f = txt.find("集火")
        if pos_f >= 0:
            for ch in txt[pos_f + 2:pos_f + 7]:
                if ch.isdigit():
                    focus_id = int(ch)
                    break
            if focus_id is not None:
                break
    target = None
    target_id = None
    if enemies:
        focus_target = None
        if focus_id is not None:
            for e in enemies:
                if int(e.get("id", -1)) == focus_id:
                    focus_target = e
                    break
        if focus_target is not None:
            target = focus_target
        elif my_team is not None and teammates:
            cx = sum(float(t["x"]) for t in teammates) / len(teammates)
            cy = sum(float(t["y"]) for t in teammates) / len(teammates)
            def tscore(t):
                dme = math.hypot(float(t["x"]) - mx, float(t["y"]) - my)
                dc = math.hypot(float(t["x"]) - cx, float(t["y"]) - cy)
                return dme + 0.55 * dc
            target = min(enemies, key=tscore)
        else:
            target = min(enemies, key=lambda t: math.hypot(float(t["x"]) - mx, float(t["y"]) - my))
        target_id = int(target.get("id", -1))
    tx = ty = 0.0
    dist_t = 1e9
    target_goal = mang
    los = False
    lead_tx = lead_ty = 0.0
    if target is not None:
        tx, ty = float(target["x"]), float(target["y"])
        dx, dy = tx - mx, ty - my
        dist_t = math.hypot(dx, dy)
        # lead target for normal bullet / laser/other direct shots
        tv = vel.get(target_id, (0.0, 0.0))
        bullet_units = 4.5 * S / 50.0
        t_lead = min(18.0, dist_t / max(bullet_units, 1e-6))
        lead_tx = tx + tv[0] * t_lead * 0.65
        lead_ty = ty + tv[1] * t_lead * 0.65
        target_goal = goal_angle(lead_tx - mx, lead_ty - my)
        los = not mi.los_blocked(mx, my, tx, ty)

    # ---------- crate seeking ----------
    crate_target = None
    crates = obs.get("crates") or []
    if enemies and crates and phase == "playing":
        # only seek when not under immediate threat; prefer useful nearby crates
        best_c = None
        best_cd = 1e9
        need_item = (weapon == "bullet" and equipment is None) or (weapon in ("mine",))
        for c in crates:
            try:
                cxr, cyr = float(c["x"]), float(c["y"])
            except Exception:
                continue
            if all_our_team and (c.get("weapon") in ("mine", "frag", "homing", "remote")):
                continue
            d = math.hypot(cxr - mx, cyr - my)
            useful = need_item or dist_t > 3.0 * S
            if d < (6.5 * S if useful else 2.2 * S) and d < best_cd:
                # don't chase crate into immediate danger if enemy very close
                if dist_t > 1.8 * S or d < 1.2 * S:
                    best_cd = d
                    best_c = c
        crate_target = best_c

    # ---------- threats for dodging ----------
    threats, segs, mines = build_threats(obs, me, mi, my_id, my_team)
    known_mines = [m for m in known_mines if m[2] > tick]
    for kmx, kmy, _exp in known_mines:
        if abs(kmx - mx) < 3.2 * S and abs(kmy - my) < 3.2 * S:
            mines.append((kmx, kmy))
    n_threats = len(threats) + len(segs) + len(mines)
    # Should we dodge? only when threat actually close/relevant (build_threats prefiltered)
    # static segs/mines only matter if near current path
    current_static = static_risk_position(mx, my, segs, mines, mi)
    need_dodge = bool(threats) or current_static > 1e-6

    # ---------- weapon-specific aiming / firing ----------
    chosen_fire = False
    chosen_say = None
    chosen_thought = ""
    controls = [False, False, False, False]  # left, right, forward, backward
    special_locked = False
    remote_steer = False

    # helper for direct friendly corridor check
    def friendly_in_line(angle_deg, max_dist):
        if not teammates:
            return False
        dx, dy = dir_vec(angle_deg)
        for tm in teammates:
            rx, ry = float(tm["x"]) - mx, float(tm["y"]) - my
            proj = rx * dx + ry * dy
            if -0.2 * S < proj < min(max_dist, 8.0 * S):
                perp = abs(rx * dy - ry * dx)
                if perp < 0.55 * S:
                    return True
        return False

    def best_laser_aimer_hit():
        aimer = me.get("my_aimer")
        if not aimer and obs.get("aimers"):
            for a in obs.get("aimers") or []:
                if a.get("owner") == my_id:
                    aimer = a.get("points")
                    break
        if not aimer or len(aimer) < 2:
            return False, False
        # returns (hits_enemy, hits_teammate)
        he = False
        ht = False
        for t in enemies:
            px, py = float(t["x"]), float(t["y"])
            for i in range(len(aimer) - 1):
                if point_seg_dist(px, py, aimer[i][0], aimer[i][1], aimer[i + 1][0], aimer[i + 1][1]) < 0.34 * S:
                    he = True
                    break
            if he: break
        for t in teammates:
            px, py = float(t["x"]), float(t["y"])
            for i in range(len(aimer) - 1):
                if point_seg_dist(px, py, aimer[i][0], aimer[i][1], aimer[i + 1][0], aimer[i + 1][1]) < 0.42 * S:
                    ht = True
                    break
            if ht: break
        return he, ht

    def muzzle_wall_clear(angle_deg, margin=0.85):
        # distance from muzzle along heading to wall, measured from center
        dx, dy = dir_vec(angle_deg)
        mxp = mx + dx * (0.3025 * S)
        myp = my + dy * (0.3025 * S)
        return mi.ray_wall_dist(mxp, myp, angle_deg, 2.0 * S) > margin * S

    def normal_fire_ok(angle_deg, dist_limit=1e9):
        if target is None or phase != "playing":
            return False
        if not muzzle_wall_clear(angle_deg):
            return False
        if friendly_in_line(angle_deg, max(dist_t, 1.5 * S)):
            return False
        return True

    def self_ricochet_risk(angle_deg):
        # predict our own normal bullet path and avoid shots that loop back at us
        if target is None:
            return False
        dx, dy = dir_vec(angle_deg)
        sx = mx + dx * 0.3025 * S
        sy = my + dy * 0.3025 * S
        spd = 4.5 * S / 50.0
        path = trace_bullet_path(mi, sx, sy, dx * spd, dy * spd, 68)
        hit_i = 999
        for i, (px, py) in enumerate(path):
            if math.hypot(px - tx, py - ty) < 0.34 * S:
                hit_i = i
                break
        for i, (px, py) in enumerate(path):
            if i < 3:
                continue
            if math.hypot(px - mx, py - my) < 0.38 * S:
                min_gap = 10 if all_our_team else 4
                if i < hit_i + min_gap:
                    return True
                break
        return False

    def point_near_mine(px, py, radius=1.05):
        for mmx, mmy in mines:
            if math.hypot(px - mmx, py - mmy) < radius * S:
                return True
        for mmx, mmy, _exp in known_mines:
            if math.hypot(px - mmx, py - mmy) < radius * S:
                return True
        return False

    def pulse_want_fire(condition):
        nonlocal chosen_fire
        # rising edge-ish pulse; requires previous output fire False for trigger
        if condition and not last_fire_out:
            chosen_fire = True
            return True
        return False

    # remote missile steering
    rc = me.get("my_rc_missile")
    if weapon == "remote" and isinstance(rc, dict):
        remote_steer = True
        special_locked = True
        # steer missile toward target (or enemy nearest)
        rcx, rcy = float(rc.get("x", mx)), float(rc.get("y", my))
        rang = float(rc.get("angle", mang))
        if target is not None:
            d_self = math.hypot(rcx - mx, rcy - my)
            des = goal_angle(tx - rcx, ty - rcy)
            diff = norm_angle(des - rang)
            if d_self > 0.9 * S:
                if diff > 7.0: controls[1] = True
                elif diff < -7.0: controls[0] = True
            else:
                # let it clear the launcher first
                pass
        chosen_fire = False
        chosen_thought = "遥控导弹"
    elif weapon == "remote":
        if target is not None:
            direct_goal = goal_angle(tx - mx, ty - my)
            diff = norm_angle(direct_goal - mang)
            if abs(diff) > 5.0:
                if diff > 0: controls[1] = True
                else: controls[0] = True
            fire_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
            fdiff = norm_angle(direct_goal - fire_ang)
            if abs(fdiff) <= 9.0 and muzzle_wall_clear(fire_ang, 1.0) and not friendly_in_line(fire_ang, max(dist_t, 2.0 * S)) and dist_t > 0.8 * S:
                pulse_want_fire(True)
            chosen_thought = "发射遥控"
        else:
            chosen_thought = "警戒"
    elif weapon == "death_ray":
        rd = me.get("my_death_ray")
        if isinstance(rd, dict):
            special_locked = True
            chosen_fire = False
            chosen_thought = "死光蓄力" if rd.get("phase") == "charging" else "死光发射"
        else:
            # rotate toward target and trigger when roughly aligned
            if target is not None:
                direct_goal = goal_angle(tx - mx, ty - my)
                diff = norm_angle(direct_goal - mang)
                if diff > 5.0: controls[1] = True
                elif diff < -5.0: controls[0] = True
                fire_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
                fdiff = norm_angle(direct_goal - fire_ang)
                # friendly in front cone check
                fh = False
                if teammates:
                    for tm in teammates:
                        rx, ry = float(tm["x"]) - mx, float(tm["y"]) - my
                        if math.hypot(rx, ry) < dist_t and abs(norm_angle(goal_angle(rx, ry) - fire_ang)) < 16.0:
                            fh = True
                            break
                if abs(fdiff) <= 10.0 and not fh and dist_t < 16.0 * S:
                    if pulse_want_fire(True):
                        pass
                chosen_thought = "准备死光"
            else:
                chosen_thought = "警戒"
    elif weapon == "frag":
        frag = me.get("my_frag")
        if isinstance(frag, dict):
            special_locked = False
            # detonate when good
            fx, fy = float(frag["x"]), float(frag["y"])
            can = bool(frag.get("can_detonate", True))
            near_enemy = any(math.hypot(float(e["x"]) - fx, float(e["y"]) - fy) < 1.65 * S for e in enemies)
            near_team = any(math.hypot(float(t["x"]) - fx, float(t["y"]) - fy) < 2.2 * S for t in teammates)
            self_d = math.hypot(mx - fx, my - fy)
            if self_d < 2.0 * S:
                # move away from our flying frag
                away = goal_angle(mx - fx, my - fy)
                ad = norm_angle(away - mang)
                if ad > 5.0: controls[1] = True
                elif ad < -5.0: controls[0] = True
                if abs(ad) < 45.0:
                    dxa, dya = dir_vec(mang)
                    if not mi.blocked(mx + dxa * 0.10 * S, my + dya * 0.10 * S, 0.20 * S):
                        controls[2] = True
            if can and near_enemy and not near_team and self_d > 4.0 * S:
                pulse_want_fire(True)
                chosen_thought = "引爆破片"
            else:
                chosen_thought = "破片飞行"
        else:
            if target is not None:
                diff = norm_angle(target_goal - mang)
                if abs(diff) > 5.0:
                    if diff > 0: controls[1] = True
                    else: controls[0] = True
                fire_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
                fdiff = norm_angle(target_goal - fire_ang)
                if dist_t < 3.6 * S:
                    # keep away; do not launch frag at point blank
                    if mi.ray_wall_dist(mx, my, (fire_ang + 180.0) % 360.0, 1.0 * S) > 0.7 * S:
                        controls[3] = True
                    chosen_thought = "后撤破片"
                else:
                    if abs(fdiff) <= 8.0 and muzzle_wall_clear(fire_ang, 1.0) and not friendly_in_line(fire_ang, max(dist_t, 2.0 * S)):
                        pulse_want_fire(True)
                    chosen_thought = "发射破片"
            else:
                chosen_thought = "警戒"
    elif weapon == "gatling":
        # hold fire while aiming
        if target is not None:
            diff = norm_angle(target_goal - mang)
            if abs(diff) > 5.0:
                if diff > 0: controls[1] = True
                else: controls[0] = True
            fire_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
            fdiff = norm_angle(target_goal - fire_ang)
            if abs(fdiff) <= 18.0 and muzzle_wall_clear(fire_ang, 1.15) and not friendly_in_line(fire_ang, max(dist_t, 1.5 * S)):
                chosen_fire = True
                chosen_thought = "加特林扫射"
            else:
                chosen_thought = "瞄准加特林"
            # keep distance if close
            if dist_t < 2.0 * S:
                if not mi.blocked(mx - dir_vec(fire_ang)[0] * 0.08 * S, my - dir_vec(fire_ang)[1] * 0.08 * S, 0.20 * S):
                    controls[3] = True
        else:
            chosen_thought = "警戒"
    elif weapon == "homing":
        if target is not None:
            direct_goal = goal_angle(tx - mx, ty - my)
            diff = norm_angle(direct_goal - mang)
            if abs(diff) > 5.0:
                if diff > 0: controls[1] = True
                else: controls[0] = True
            fire_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
            fdiff = norm_angle(direct_goal - fire_ang)
            if abs(fdiff) <= 8.0 and muzzle_wall_clear(fire_ang, 1.0) and not friendly_in_line(fire_ang, max(dist_t, 2.0 * S)) and dist_t > 1.2 * S:
                pulse_want_fire(True)
            # back away to make enemy closer to missile than self
            if mi.ray_wall_dist(mx, my, (fire_ang + 180.0) % 360.0, 1.0 * S) > 0.7 * S:
                controls[3] = True
            chosen_thought = "追踪导弹"
        else:
            chosen_thought = "警戒"
    elif weapon == "mine":
        if me.get("mines_left", 0) > 0:
            # drop mines while advancing so they trail behind; then get back to bullets
            if target is not None:
                diff = norm_angle(target_goal - mang)
                if abs(diff) > 12.0:
                    if diff > 0: controls[1] = True
                    else: controls[0] = True
                else:
                    dx, dy = dir_vec(mang)
                    if not mi.blocked(mx + dx * 0.10 * S, my + dy * 0.10 * S, 0.20 * S):
                        controls[2] = True
                    elif diff >= 0: controls[1] = True
                    else: controls[0] = True
            # drop on rising edge; we pulse every other tick
            if not last_fire_out:
                chosen_fire = True
                fire_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
                dxm, dym = dir_vec(fire_ang)
                known_mines.append((mx - dxm * 0.42 * S, my - dym * 0.42 * S, tick + 320))
            chosen_thought = "布雷中"
        else:
            chosen_thought = "瞄准敌人"
    elif weapon == "laser":
        own_laser_active = any(l.get("owner") == my_id for l in (obs.get("lasers") or []))

        def laser_check(ang_deg):
            dxm, dym = dir_vec(ang_deg)
            sx = mx + dxm * 0.3025 * S
            sy = my + dym * 0.3025 * S
            segs_l = trace_laser_segments(mi, sx, sy, ang_deg, 11.2 * S)
            cum = 0.0
            best_enemy = 1e18
            for ax, ay, bx, by in segs_l:
                slen = math.hypot(bx - ax, by - ay)
                for e in enemies:
                    d = point_seg_dist(float(e["x"]), float(e["y"]), ax, ay, bx, by)
                    if d < 0.34 * S and cum > 0.14 * S:
                        if cum < best_enemy:
                            best_enemy = cum
                for tm in teammates:
                    d = point_seg_dist(float(tm["x"]), float(tm["y"]), ax, ay, bx, by)
                    if d < 0.42 * S:
                        return False
                if cum > 0.65 * S and point_seg_dist(mx, my, ax, ay, bx, by) < 0.34 * S:
                    return False
                cum += slen
            return best_enemy < 1e17

        direct_goal = target_goal
        if target is not None:
            direct_goal = goal_angle(tx - mx, ty - my)
        if own_laser_active:
            chosen_thought = "激光发射"
        else:
            # test no-turn / left / right, firing along the post-turn heading
            options = [(False, False, mang), (True, False, (mang - 10.0) % 360.0), (False, True, (mang + 10.0) % 360.0)]
            found = None
            best_err = 999.0
            for cl, cr, ang in options:
                if laser_check(ang):
                    err = abs(norm_angle(direct_goal - ang)) if target is not None else 0.0
                    if err < best_err:
                        best_err = err
                        found = (cl, cr, ang)
            if found is not None:
                controls[0], controls[1] = found[0], found[1]
                if not last_fire_out:
                    chosen_fire = True
                chosen_thought = "激光锁定"
            else:
                sol = None
                for step in range(1, 7):
                    for sgn in (-1, 1):
                        ang = (mang + sgn * step * 10.0) % 360.0
                        if laser_check(ang):
                            sol = ang
                            break
                    if sol is not None:
                        break
                if sol is not None:
                    diff_l = norm_angle(sol - mang)
                    if diff_l > 0: controls[1] = True
                    elif diff_l < 0: controls[0] = True
                    chosen_thought = "调整激光"
                elif target is not None:
                    diff_l = norm_angle(direct_goal - mang)
                    if diff_l > 5.0: controls[1] = True
                    elif diff_l < -5.0: controls[0] = True
                    chosen_thought = "瞄准激光"
                else:
                    chosen_thought = "警戒"
    else:
        # normal bullet handling below (or el_toro equipment)
        chosen_thought = ""

    # el_toro: do not self-charge; treat as normal bullets for safety
    toro_triggered = False
    if False and isinstance(equipment, dict) and equipment.get("kind") == "el_toro" and weapon == "bullet":
        phase_e = equipment.get("phase")
        if phase_e == "ready" and target is not None and 1.3 * S < dist_t < 3.4 * S and int(me.get("live_bullets", 0)) == 0:
            diff = norm_angle(target_goal - mang)
            if abs(diff) <= 10.0 and not friendly_in_line(mang, max(dist_t, 2.0 * S)) and muzzle_wall_clear(mang, 0.8):
                # charge toward target; forward will be held during charge/run
                if pulse_want_fire(True):
                    toro_triggered = True
                chosen_thought = "蛮牛冲锋"
        elif phase_e in ("charge", "running"):
            controls[2] = True
            special_locked = True
            chosen_fire = False
            chosen_thought = "蛮牛冲锋"

    # ---------- normal combat / navigation when not special handled ----------
    handled_weapons = ("remote", "death_ray", "frag", "gatling", "homing", "mine", "laser")
    if weapon not in handled_weapons and not toro_triggered:
        # if we have el_toro charging/running handled above
        eq_phase = equipment.get("phase") if isinstance(equipment, dict) and equipment.get("kind") == "el_toro" else None
        if eq_phase in ("charge", "running"):
            controls[2] = True
            chosen_fire = False
        else:
            # aiming and movement
            if target is not None:
                diff = norm_angle(target_goal - mang)
                # navigation target: crate or enemy when blocked
                nav_x, nav_y = tx, ty
                seeking_crate = False
                if crate_target is not None:
                    cdx, cdy = float(crate_target["x"]) - mx, float(crate_target["y"]) - my
                    if math.hypot(cdx, cdy) < (4.0 * S if dist_t > 2.5 * S else 1.5 * S):
                        nav_x, nav_y = float(crate_target["x"]), float(crate_target["y"])
                        seeking_crate = True
                need_nav = (not los) or seeking_crate
                nav_goal = target_goal
                if need_nav:
                    # if line to nav target blocked, use grid waypoint
                    if mi.los_blocked(mx, my, nav_x, nav_y):
                        wx, wy = mi.next_waypoint(mx, my, nav_x, nav_y)
                        nav_goal = goal_angle(wx - mx, wy - my)
                    else:
                        nav_goal = goal_angle(nav_x - mx, nav_y - my)
                # Determine desired turns leading to aim when combat clear, else navigate
                if not los and not seeking_crate:
                    # move along path; still turn to shoot if enemy visible? not visible -> navigate
                    turn_diff = norm_angle(nav_goal - mang)
                    if turn_diff > 5.0: controls[1] = True
                    elif turn_diff < -5.0: controls[0] = True
                    cur_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
                    post_diff = norm_angle(nav_goal - cur_ang)
                    # if roughly facing waypoint, drive forward (unless firing lock)
                    if abs(post_diff) < 40.0:
                        dxw, dyw = dir_vec(cur_ang)
                        if not mi.blocked(mx + dxw * 0.11 * S, my + dyw * 0.11 * S, 0.21 * S) and not point_near_mine(mx + dxw * 0.9 * S, my + dyw * 0.9 * S):
                            if forward_allowed:
                                controls[2] = True
                        else:
                            # turn to find open direction
                            if post_diff >= 0: controls[1] = True
                            else: controls[0] = True
                    # occasionally fire if aligned to enemy and muzzle clear (ricochet chance)
                    if not all_our_team and abs(norm_angle(target_goal - cur_ang)) <= 7.0 and normal_fire_ok(cur_ang) and len(recent_fires) == 0:
                        if me.get("live_bullets", 0) < int(me.get("max_bullets", 5)):
                            if not last_fire_out and not self_ricochet_risk(cur_ang):
                                chosen_fire = True
                                chosen_thought = "盲射弹墙"
                    else:
                        chosen_thought = "绕路接近"
                elif seeking_crate and crate_target is not None:
                    # pick crate if no enemy super close, else aim enemy
                    close_enemy = dist_t < 2.4 * S
                    if close_enemy and los:
                        # engage
                        turn_diff = norm_angle(target_goal - mang)
                        if turn_diff > 5.0: controls[1] = True
                        elif turn_diff < -5.0: controls[0] = True
                        cur_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
                        eff_max = min(int(me.get("max_bullets", 5)), 2) if all_our_team else int(me.get("max_bullets", 5))
                        if abs(norm_angle(target_goal - cur_ang)) <= 7.0 and normal_fire_ok(cur_ang):
                            if me.get("live_bullets", 0) < eff_max and (not recent_fires or tick - recent_fires[-1] >= 3):
                                if not last_fire_out and not self_ricochet_risk(cur_ang):
                                    chosen_fire = True
                                    chosen_thought = "开火!"
                        if not mi.blocked(mx - dir_vec(cur_ang)[0] * 0.08 * S, my - dir_vec(cur_ang)[1] * 0.08 * S, 0.2 * S):
                            controls[3] = True
                    else:
                        turn_diff = norm_angle(nav_goal - mang)
                        if turn_diff > 5.0: controls[1] = True
                        elif turn_diff < -5.0: controls[0] = True
                        cur_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
                        if abs(norm_angle(nav_goal - cur_ang)) < 40.0:
                            dxw, dyw = dir_vec(cur_ang)
                            if not mi.blocked(mx + dxw * 0.11 * S, my + dyw * 0.11 * S, 0.21 * S) and not point_near_mine(mx + dxw * 0.9 * S, my + dyw * 0.9 * S):
                                if forward_allowed:
                                    controls[2] = True
                            elif norm_angle(nav_goal - cur_ang) >= 0: controls[1] = True
                            else: controls[0] = True
                        chosen_thought = "去捡道具"
                else:
                    # LOS clear: standard aim + fight movement
                    if abs(diff) > 5.0:
                        if diff > 0: controls[1] = True
                        else: controls[0] = True
                    cur_ang = (mang + (10.0 if controls[1] else 0.0) - (10.0 if controls[0] else 0.0)) % 360.0
                    # movement: approach if far, back off if close, keep moving
                    moved = False
                    if abs(diff) < 40.0:
                        if dist_t > 4.2 * S:
                            if controls[2] is False and mi.ray_wall_dist(mx, my, cur_ang, 1.2 * S) > 0.9 * S and not point_near_mine(mx + dir_vec(cur_ang)[0] * 0.9 * S, my + dir_vec(cur_ang)[1] * 0.9 * S):
                                if forward_allowed:
                                    controls[2] = True
                                    moved = True
                        elif dist_t < 2.1 * S:
                            if mi.ray_wall_dist(mx, my, (cur_ang + 180.0) % 360, 1.0 * S) > 0.7 * S and not point_near_mine(mx - dir_vec(cur_ang)[0] * 0.9 * S, my - dir_vec(cur_ang)[1] * 0.9 * S):
                                controls[3] = True
                                moved = True
                        else:
                            # moderate range: keep space from walls, alternate direction
                            dxc, dyc = dir_vec(cur_ang)
                            front_clear = mi.ray_wall_dist(mx, my, cur_ang, 2.5 * S)
                            back_clear = mi.ray_wall_dist(mx, my, (cur_ang + 180.0) % 360, 2.5 * S)
                            back_mine = point_near_mine(mx - dxc * 0.9 * S, my - dyc * 0.9 * S)
                            front_mine = point_near_mine(mx + dxc * 0.9 * S, my + dyc * 0.9 * S)
                            want_back = None
                            if not back_mine and not front_mine:
                                if front_clear > 1.5 * S and back_clear > 1.5 * S:
                                    want_back = (tick // 18) % 2 == 0
                                elif back_clear > front_clear + 0.3 * S:
                                    want_back = True
                                elif front_clear > back_clear + 0.3 * S:
                                    want_back = False
                            elif not back_mine:
                                want_back = True
                            elif not front_mine:
                                want_back = False
                            if want_back is True and back_clear > 0.7 * S:
                                controls[3] = True
                                moved = True
                            elif want_back is False and forward_allowed and front_clear > 0.9 * S:
                                controls[2] = True
                                moved = True
                    # firing
                    fdiff = norm_angle(target_goal - cur_ang)
                    if abs(fdiff) <= 8.0 and normal_fire_ok(cur_ang):
                        live_b = int(me.get("live_bullets", 0))
                        max_b = int(me.get("max_bullets", 5))
                        cd_min = 4 if all_our_team else 3
                        cooldown_ok = (not recent_fires) or (tick - recent_fires[-1] >= cd_min)
                        # if near max bullets, only shoot when very well aligned or close
                        if all_our_team:
                            slot_ok = live_b < min(max_b, 2)
                        else:
                            slot_ok = live_b < max_b and (live_b < max_b - 1 or abs(fdiff) <= 4.0 or dist_t < 5.0 * S)
                        if cooldown_ok and slot_ok and not last_fire_out and not self_ricochet_risk(cur_ang):
                            chosen_fire = True
                            chosen_thought = "开火!"
                        else:
                            chosen_thought = "瞄准敌人"
                    else:
                        chosen_thought = "瞄准敌人" if abs(fdiff) > 8.0 else "稳住准星"
            else:
                # no enemies (aftermath) - just survive
                chosen_thought = "残局收尾" if phase == "aftermath" else "警戒"
                controls = [False, False, False, False]
                chosen_fire = False

    # ---------- dodge override ----------
    # If threatened, choose evasive action (unless locked by remote/death ray/toro)
    if need_dodge and not special_locked and not (isinstance(equipment, dict) and equipment.get("kind") == "el_toro" and equipment.get("phase") in ("charge", "running")):
        # For weapon mine dropping we still allow dodge; drop fire maybe
        if not special_locked:
            act = choose_dodge_action(mi, mx, my, mang, threats, segs, mines, target_goal)
            if act is not None:
                dl, dr, df, db = act
                # respect forward-after-fire safety
                if df and not forward_allowed:
                    df = False
                # avoid colliding wall by stepping? choose_dodge already simulated but if forward blocked it stays
                controls[0], controls[1], controls[2], controls[3] = dl, dr, df, db
                # keep firing opportunistically only if aligned after chosen turn and not special frag manual etc.
                # do not overwrite chosen_fire True from weapon logic; if none, allow normal shot when safe
                if weapon == "bullet" and target is not None and phase == "playing" and not chosen_fire:
                    new_ang = (mang + (10.0 if dr else 0.0) - (10.0 if dl else 0.0)) % 360.0
                    # disable firing into wall or teammate
                    eff_max = min(int(me.get("max_bullets", 5)), 2) if all_our_team else int(me.get("max_bullets", 5))
                    if abs(norm_angle(target_goal - new_ang)) <= 7.0 and muzzle_wall_clear(new_ang) and not friendly_in_line(new_ang, max(dist_t, 1.5 * S)):
                        if (not recent_fires or tick - recent_fires[-1] >= 4) and int(me.get("live_bullets", 0)) < eff_max:
                            if not last_fire_out and not self_ricochet_risk(new_ang):
                                chosen_fire = True
                if chosen_thought == "" or chosen_thought in ("开火!", "瞄准敌人", "稳住准星", "绕路接近"):
                    chosen_thought = "躲子弹"

    # ---------- enforce remote/deathray lock ----------
    if weapon == "distance": pass
    if weapon == "remote" and isinstance(me.get("my_rc_missile"), dict):
        # only left/right allowed
        controls[2] = False
        controls[3] = False
    if weapon == "gatling":
        gat = me.get("gatling") or {}
        if chosen_fire or gat.get("active") or gat.get("spinning"):
            controls[2] = False
    if weapon == "death_ray" and isinstance(me.get("my_death_ray"), dict):
        controls = [False, False, False, False]
        chosen_fire = False
    if isinstance(equipment, dict) and equipment.get("kind") == "el_toro" and equipment.get("phase") in ("charge", "running"):
        # ram keeps forward
        controls[0] = controls[1] = controls[3] = False
        controls[2] = True
        chosen_fire = False

    # ---------- enforce fire trigger latch / cooldown ----------
    if chosen_fire:
        if last_fire_out and weapon != "gatling":
            chosen_fire = False
        # for normal bullet count firing
        if weapon == "bullet" and (phase != "playing" or target is None):
            chosen_fire = False
    if chosen_fire and weapon == "bullet" and not toro_triggered:
        recent_fires.append(tick)
        if len(recent_fires) > 4:
            recent_fires = recent_fires[-4:]
    last_fire_out = bool(chosen_fire)

    # record forward usage for bullet self-hit safety
    if controls[2]:
        if active_fires:
            fwd_ticks.append(tick)
            if len(fwd_ticks) > 5:
                fwd_ticks = fwd_ticks[-5:]
        elif last_fire_out and weapon == "bullet":
            # firing same tick doesn't count for new bullet
            pass
    # Note: if firing and pressing forward on same tick, new fire's F+1 window will check fwd_ticks only ticks > F.

    # ---------- thoughts & say ----------
    if chosen_thought == "":
        chosen_thought = "战斗"
    if not (tick - last_thought_tick >= 5) and chosen_thought == last_thought:
        thought_out = ""
    else:
        thought_out = thought_for(tick, chosen_thought)
        last_thought_tick = tick
        last_thought = chosen_thought

    say_out = None
    if my_team is not None and tick - last_say_tick >= 5:
        prev_weapon_state = last_weapon
        msg = None
        if tick == 0:
            msg = "准备战斗，注意友军火线"
        elif weapon != prev_weapon_state and weapon in ("laser", "frag", "gatling", "homing", "remote", "death_ray", "mine"):
            msg = "我拿到" + weapon + "，准备输出"
        elif crate_target is not None and last_crate_say_tick < tick - 25:
            msg = f"我去捡道具，掩护我"
            last_crate_say_tick = tick
        elif threats or current_static > 1e-6:
            msg = "小心子弹，注意躲避"
        elif target_id is not None and target_id != last_target_id:
            msg = f"集火{target_id}号敌人"
        elif tick - last_say_tick >= 45 and target_id is not None:
            msg = f"我在打{target_id}号，保持移动"
        if msg and msg != last_say_text:
            say_out = msg[:64]
            last_say_tick = tick
            last_say_text = say_out
        elif msg and msg == last_say_text and tick - last_say_tick >= 12:
            say_out = msg[:64]
            last_say_tick = tick
    last_target_id = target_id
    last_weapon = weapon
    last_crate_target = crate_target.get("x") if crate_target is not None else None

    action = {
        "round": obs.get("round"),
        "tick": obs.get("tick"),
        "forward": bool(controls[2]),
        "backward": bool(controls[3]),
        "left": bool(controls[0]),
        "right": bool(controls[1]),
        "fire": bool(chosen_fire),
    }
    if thought_out:
        action["thought"] = thought_out
    if say_out:
        action["say"] = say_out
    # Update last fire out state (for next tick)
    last_fire_out = bool(action["fire"])
    return action

def main():
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            obs = json.loads(line)
            if obs.get("type") == "end":
                break
            act = handle(obs)
            if act is not None:
                sys.stdout.write(json.dumps(act, ensure_ascii=False, separators=(",", ":")) + "\n")
                sys.stdout.flush()
        except Exception as e:
            # fail-safe empty action, but keep protocol tags
            try:
                rnd = obs.get("round") if isinstance(obs, dict) else None
                tk = obs.get("tick") if isinstance(obs, dict) else None
            except Exception:
                rnd = tk = None
            try:
                sys.stdout.write(json.dumps({"round": rnd, "tick": tk, "forward": False, "backward": False,
                                             "left": False, "right": False, "fire": False}) + "\n")
                sys.stdout.flush()
            except Exception:
                pass
            sys.stderr.write("bot error: " + repr(e) + "\n")
            sys.stderr.flush()

if __name__ == "__main__":
    main()
