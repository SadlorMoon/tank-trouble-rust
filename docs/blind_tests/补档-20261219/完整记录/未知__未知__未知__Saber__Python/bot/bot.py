#!/usr/bin/env python3
"""Tank Trouble (Pure-4399 v4.0) black-box bot.

Zero third-party dependencies: ctypes wrapper around sdk/libtank_sim.so.
Strategy: grid BFS navigation + simulator-exact firing solutions (bouncing
lead-swept shots) + simulator-probed dodge plans under incoming fire.
"""
import json
import math
import sys
import time
import traceback
from collections import deque
from pathlib import Path


def _load_sim_client():
    here = Path(__file__).resolve().parent
    for cand in (here, here.parent.parent / "sdk", Path("sdk"), Path(".")):
        if (cand / "sim_client.py").is_file():
            sys.path.insert(0, str(cand))
            from sim_client import SimClient  # type: ignore
            return SimClient
    raise RuntimeError("sim_client.py not found")


SimClient = _load_sim_client()
sim = SimClient()
try:
    RULES = sim.rules()
except Exception:
    RULES = {}

KF, KB, KL, KR, KS = 1, 2, 4, 8, 16

# ---- tunables ----
TURN_DEADBAND = 5.0
FWD_MAX_DEG = 55.0
RESERVE = 2              # free bullet slots we try to keep
SHOT_MAX_TICKS = 110
SHOT_SWEEP = (0, 3, -3, 6, -6, 10, -10, 15, -15, 22, -22, 30, -30)
PROBE_TICKS = 12
PROBE_THREAT_TICKS = 22
PROBE_TIME_BUDGET = 0.011
SHOT_TIME_BUDGET = 0.007
PREF_MIN_RANGE = 1.05     # * S
PREF_MAX_RANGE = 5.0      # * S


def nrm(a):
    return (a + 180.0) % 360.0 - 180.0


def ang_between(x0, y0, x1, y1):
    return math.degrees(math.atan2(x1 - x0, -(y1 - y0))) % 360.0


def dang(a, b):
    return nrm(b - a)


def d2(ax, ay, bx, by):
    return math.hypot(ax - bx, ay - by)


DIRS = ["北", "东北", "东", "东南", "南", "西南", "西", "西北"]


def dir_name(bearing):
    return DIRS[int(((bearing % 360.0) + 22.5) // 45.0) % 8]


# ------------------------------------------------------------------ grid
class Grid:
    def __init__(self, maze):
        self.S = float(maze.get("scale", 64.0) or 64.0)
        self.W = max(1, int(maze.get("width", 1) or 1))
        self.H = max(1, int(maze.get("height", 1) or 1))
        self.block = set()
        S = self.S
        for seg in (maze.get("walls") or []):
            try:
                x1, y1, x2, y2 = float(seg[0]), float(seg[1]), float(seg[2]), float(seg[3])
            except Exception:
                continue
            if abs(x1 - x2) < 1e-6:
                gx = int(round(x1 / S))
                ya, yb = (y1, y2) if y1 <= y2 else (y2, y1)
                c0 = int(math.floor(ya / S + 1e-6))
                c1 = int(math.ceil(yb / S - 1e-6))
                for cy in range(c0, c1):
                    self._mark(gx, cy, "W")
                    self._mark(gx - 1, cy, "E")
            elif abs(y1 - y2) < 1e-6:
                gy = int(round(y1 / S))
                xa, xb = (x1, x2) if x1 <= x2 else (x2, x1)
                c0 = int(math.floor(xa / S + 1e-6))
                c1 = int(math.ceil(xb / S - 1e-6))
                for cx in range(c0, c1):
                    self._mark(cx, gy, "N")
                    self._mark(cx, gy - 1, "S")

    def _mark(self, cx, cy, d):
        if 0 <= cx < self.W and 0 <= cy < self.H:
            self.block.add((cx, cy, d))

    def cell(self, x, y):
        cx = int(x // self.S)
        cy = int(y // self.S)
        return (min(self.W - 1, max(0, cx)), min(self.H - 1, max(0, cy)))

    def center(self, c):
        return ((c[0] + 0.5) * self.S, (c[1] + 0.5) * self.S)

    def open(self, a, b):
        ax, ay = a
        bx, by = b
        if bx == ax + 1:
            d = "E"
        elif bx == ax - 1:
            d = "W"
        elif by == ay + 1:
            d = "S"
        elif by == ay - 1:
            d = "N"
        else:
            return False
        return (ax, ay, d) not in self.block

    def bfs(self, src, dst):
        if src == dst:
            return [src]
        prev = {src: None}
        q = deque([src])
        while q:
            c = q.popleft()
            cx, cy = c
            for n in ((cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)):
                if not (0 <= n[0] < self.W and 0 <= n[1] < self.H):
                    continue
                if n in prev:
                    continue
                if not self.open(c, n):
                    continue
                prev[n] = c
                if n == dst:
                    path = [n]
                    while prev[path[-1]] is not None:
                        path.append(prev[path[-1]])
                    path.reverse()
                    return path
                q.append(n)
        return None


# ------------------------------------------------------------------ state
grid = None
grid_sig = None
path = []
path_src = None
path_dst = None
vel = {}
prev_seen = {}
last_fire_tick = -99
prev_fire_key = False
stuck_n = 0
stuck_dir = 0
last_move = None
last_thought = (None, -99)
last_say_tick = -99
last_say_text = ""
warmed = False
DEBUG = "--debug" in sys.argv


def step_pose(keys, my_idx, n, my_id):
    row = [0] * n
    row[my_idx] = keys
    sim.save_slot(0)
    try:
        st = sim.step(row)
    finally:
        try:
            sim.restore_slot(0)
        except Exception:
            pass
    for t in (st.get("tanks") or []):
        if int(t.get("id", -1)) == my_id:
            return t
    return None


def first_wall_dist(px, py, pa, S, my_id):
    """Distance from the muzzle along the barrel to the first wall bounce / tank."""
    r = math.radians(pa)
    mx = px + math.sin(r) * 0.28125 * S
    my = py - math.cos(r) * 0.28125 * S
    spd = 0.09 * S
    try:
        tr = sim.trace_bullet(
            mx, my, math.sin(r) * spd, -math.cos(r) * spd,
            owner=my_id, max_ticks=8, ticks_left=250,
        )
    except Exception:
        return 99.0
    pts = tr.get("points") or []
    if len(pts) < 2:
        return 99.0
    return d2(pts[0][0], pts[0][1], pts[1][0], pts[1][1])


def polyline_threat(pts, mx, my, speed_per_tick):
    """Ticks until a beam travelling along pts reaches (mx,my), or None."""
    if not pts or len(pts) < 2:
        return None
    best = None
    acc = 0.0
    for i in range(len(pts) - 1):
        x0, y0 = pts[i][0], pts[i][1]
        x1, y1 = pts[i + 1][0], pts[i + 1][1]
        dx, dy = x1 - x0, y1 - y0
        L2 = dx * dx + dy * dy
        if L2 < 1e-9:
            continue
        t = ((mx - x0) * dx + (my - y0) * dy) / L2
        t = 0.0 if t < 0.0 else (1.0 if t > 1.0 else t)
        px, py = x0 + dx * t, y0 + dy * t
        perp = d2(mx, my, px, py)
        if best is None or perp < best[0]:
            best = (perp, acc + math.sqrt(L2) * t)
        acc += math.sqrt(L2)
    if best is None:
        return None
    perp, along = best
    return perp, along / max(1e-6, speed_per_tick)


def collect_threats(obs, me, my_id, S, deadline):
    """(ticks_until_hit, kind) for anything that would kill a stationary me."""
    out = []
    mx, my = me["x"], me["y"]
    for bl in (obs.get("bullets") or [])[:40]:
        if time.monotonic() > deadline:
            break
        try:
            tr = sim.trace_bullet_hit(
                bl["x"], bl["y"], float(bl.get("vx", 0.0)), float(bl.get("vy", 0.0)),
                owner=int(bl.get("owner", -1)), max_ticks=70,
                ticks_left=int(bl.get("ticks_left", 250) or 250),
            )
        except Exception:
            continue
        if tr.get("hit_tank") == my_id:
            out.append((int(tr.get("ticks") or 0), "弹"))
    for pr in (obs.get("projectiles") or [])[:30]:
        if time.monotonic() > deadline:
            break
        if "vx" not in pr:
            continue
        try:
            tr = sim.trace_bullet_hit(
                pr["x"], pr["y"], float(pr.get("vx", 0.0)), float(pr.get("vy", 0.0)),
                owner=int(pr.get("owner", -1)), max_ticks=70,
                ticks_left=int(pr.get("ticks_left") or 250),
            )
        except Exception:
            continue
        if tr.get("hit_tank") == my_id:
            out.append((int(tr.get("ticks") or 0), "特殊"))
    for lz in (obs.get("lasers") or []):
        res = polyline_threat(lz.get("points") or [], mx, my, 1.4 * S)
        if res and res[0] < 0.22 * S:
            t = int(math.ceil(res[1]))
            if 0 <= t <= 8:
                out.append((t, "激光"))
    for dr in (obs.get("death_rays") or []):
        if int(dr.get("owner", -1)) == my_id:
            continue
        pts = [dr.get("origin") or [mx, my], dr.get("end") or [mx, my]]
        if dr.get("phase") == "firing":
            res = polyline_threat(pts, mx, my, 1e9)
            if res and res[0] < 0.25 * S:
                out.append((0, "死光"))
        else:
            try:
                ox, oy = float(pts[0][0]), float(pts[0][1])
                oa = float(dr.get("angle", 0.0))
                dist = d2(ox, oy, mx, my)
                if dist < 8.0 * S and abs(dang(oa, ang_between(ox, oy, mx, my))) < 30.0:
                    left = 15 - int(dr.get("tick", 0))
                    if 0 < left <= PROBE_THREAT_TICKS:
                        out.append((left, "死光蓄力"))
            except Exception:
                pass
    for mn in (obs.get("mines") or []):
        if int(mn.get("owner", -1)) == my_id:
            continue
        if not mn.get("armed"):
            continue
        cd = mn.get("countdown")
        if cd is None:
            continue
        if d2(mx, my, mn["x"], mn["y"]) < 0.42 * S:
            out.append((int(cd), "地雷"))
    return out


def make_plans(nav_keys, n, my_idx, suppress):
    seqs = [[nav_keys] * PROBE_TICKS]
    for k in (0, KF, KB, KL, KR, KL | KF, KR | KF, KL | KB, KR | KB):
        if k == nav_keys:
            continue
        seqs.append([k] * PROBE_TICKS)
    seqs.append([KL] * 5 + [KL | KF] * (PROBE_TICKS - 5))
    seqs.append([KR] * 5 + [KR | KF] * (PROBE_TICKS - 5))
    seqs.append([KL] * 6 + [KL | KB] * (PROBE_TICKS - 6))
    seqs.append([KR] * 6 + [KR | KB] * (PROBE_TICKS - 6))
    seqs.append([KL] * 4 + [KF] * (PROBE_TICKS - 4))
    seqs.append([KR] * 4 + [KF] * (PROBE_TICKS - 4))
    plans = []
    for s in seqs:
        s = list(s)
        for r in suppress:
            if 0 <= r < len(s):
                s[r] &= ~KF
        row_keys = []
        for k in s:
            row = [0] * n
            row[my_idx] = k
            row_keys.append(row)
        plans.append(row_keys)
    return plans


def dodge(nav_keys, n, my_idx, my_id, suppress, nav_row, deadline):
    """Pick the key plan that survives longest, preferring one like our nav plan."""
    if time.monotonic() > deadline:
        return None
    try:
        plans = make_plans(nav_keys, n, my_idx, suppress)
        res = sim.probe(plans, watch=my_id)
    except Exception:
        return None
    best = None
    best_key = None
    for i, r in enumerate(res):
        ht = r.get("hit_tick")
        alive = 0 if ht is None else 1
        hit = -(int(ht) if ht is not None else 999)
        seq = [row[my_idx] for row in plans[i]]
        match = sum(1 for a, b in zip(seq, nav_row) if a == b)
        key = (alive, hit, -match)
        if best is None or key > best_key:
            best, best_key = i, key
    if best is None:
        return None
    return [row[my_idx] for row in plans[best]]


def _trace(sx, sy, ang, spd, my_id):
    a = math.radians(ang % 360.0)
    try:
        return sim.trace_bullet_hit(
            sx, sy, math.sin(a) * spd, -math.cos(a) * spd,
            owner=my_id, max_ticks=SHOT_MAX_TICKS, ticks_left=250,
        )
    except Exception:
        return None


def _sweep(sx, sy, aim, ex, ey, vx, vy, spd, my_id, eid, deadline):
    """Sweep offsets around `aim`; return (score, eid, ticks, offset) or None."""
    best = None
    for off in SHOT_SWEEP:
        if time.monotonic() > deadline:
            break
        tr = _trace(sx, sy, aim + off, spd, my_id)
        if tr is None or tr.get("hit_tank") != eid:
            continue
        ticks = int(tr.get("ticks") or 0)
        if ticks < 2:
            continue
        score = abs(off) + 6.0 * int(tr.get("bounces") or 0) + 0.03 * ticks
        if best is None or score < best[0]:
            best = (score, eid, ticks, off)
    return best


def _refine_aim(sx, sy, aim, ex, ey, vx, vy, spd, my_id, eid, rounds=3):
    """Iterate aim using the tracer's own flight time until it stops moving."""
    for _ in range(rounds):
        tr = _trace(sx, sy, aim, spd, my_id)
        if tr is None:
            break
        if tr.get("hit_tank") == eid:
            t = int(tr.get("ticks") or 0)
        else:
            # no hit yet: use the time to reach the currently predicted point
            t = d2(sx, sy, ex + vx * (d2(sx, sy, ex, ey) / spd),
                   ey + vy * (d2(sx, sy, ex, ey) / spd)) / max(1e-6, spd)
            t = int(t)
        na = ang_between(sx, sy, ex + vx * t, ey + vy * t)
        if abs(dang(aim, na)) < 0.4:
            return aim
        aim = na
    return aim


def solve_bullet(px, py, pa, enemies, my_id, S, deadline):
    """Best normal-bullet firing solution from pose (px,py,pa) degrees."""
    r = math.radians(pa)
    sx = px + math.sin(r) * 0.28125 * S
    sy = py - math.cos(r) * 0.28125 * S
    spd = 0.09 * S
    best = None
    for e in enemies[:3]:
        if time.monotonic() > deadline:
            break
        ex, ey = float(e["x"]), float(e["y"])
        eid = int(e["id"])
        vx, vy = vel.get(eid, (0.0, 0.0))
        d0 = d2(sx, sy, ex, ey)
        tof = d0 / max(1e-6, spd)
        aim = ang_between(sx, sy, ex + vx * tof, ey + vy * tof)
        aim = _refine_aim(sx, sy, aim, ex, ey, vx, vy, spd, my_id, eid)
        cand = _sweep(sx, sy, aim, ex, ey, vx, vy, spd, my_id, eid, deadline)
        if cand is not None and abs(cand[3]) > 2.0:
            aim2 = ang_between(sx, sy, ex + vx * cand[2], ey + vy * cand[2])
            if abs(dang(aim, aim2)) > 0.5:
                b2 = _sweep(sx, sy, aim2, ex, ey, vx, vy, spd, my_id, eid, deadline)
                if b2 is not None and b2[0] < cand[0]:
                    cand = b2
        if cand is not None and (best is None or cand[0] < best[0]):
            best = cand
    return best


def aim_laser(me, enemies, S):
    pts = me.get("my_aimer")
    if not pts or len(pts) < 2:
        return False
    for e in enemies:
        ex, ey = float(e["x"]), float(e["y"])
        res = polyline_threat(pts, ex, ey, 1.0)
        if res is not None and res[0] < 0.19 * S:
            return True
    return False


def main():
    global grid, grid_sig, path, path_src, path_dst, vel, prev_seen
    global last_fire_tick, prev_fire_key, stuck_n, stuck_dir, last_move
    global last_thought, last_say_tick, last_say_text, warmed

    for line in sys.stdin:
        try:
            if not line.strip():
                continue
            obs = json.loads(line)
        except Exception:
            continue
        typ = obs.get("type")
        if typ == "end":
            break
        if typ != "tick":
            continue
        t0 = time.monotonic()
        try:
            act = tick(obs, t0)
        except Exception:
            if DEBUG:
                traceback.print_exc(file=sys.stderr)
            act = {"forward": False, "backward": False, "left": False,
                   "right": False, "fire": False, "thought": "异常"}
        out = {"round": obs.get("round"), "tick": obs.get("tick")}
        out.update(act)
        print(json.dumps(out, ensure_ascii=False), flush=True)
        if DEBUG:
            el = (time.monotonic() - t0) * 1000.0
            if el > 18.0:
                print("slow tick %.1fms" % el, file=sys.stderr)


def tick(obs, t0):
    global grid, grid_sig, path, path_src, path_dst, vel, prev_seen
    global last_fire_tick, prev_fire_key, stuck_n, stuck_dir, last_move
    global last_thought, last_say_tick, last_say_text, warmed

    tick_i = int(obs.get("tick", 0))
    my_id = int(obs.get("my_id", 0))
    tanks = obs.get("tanks") or []
    n = len(tanks)
    my_idx = 0
    for i, t in enumerate(tanks):
        if int(t.get("id", -1)) == my_id:
            my_idx = i
            break
    my_tank = tanks[my_idx] if tanks else None
    me = {**(my_tank or {}), **(obs.get("me") or {})} if (my_tank or obs.get("me")) else {}

    act = {"forward": False, "backward": False, "left": False,
           "right": False, "fire": False, "thought": ""}

    if not me.get("alive"):
        prev_fire_key = False
        return act

    try:
        sim.load_obs(line)
    except Exception:
        sim.load_obs(obs)

    maze = obs.get("maze") or {}
    sig = (maze.get("width"), maze.get("height"),
           round(float(maze.get("scale", 0) or 0), 3), len(maze.get("walls") or []))
    if grid is None or sig != grid_sig:
        grid = Grid(maze)
        grid_sig = sig
        path, path_src, path_dst = [], None, None
    S = grid.S
    deadline = t0 + 0.017
    my_team = me.get("team")

    if tick_i == 0 and not warmed:
        try:
            sim.trace_bullet_hit(me["x"], me["y"], 0.0, -0.09 * S,
                                 owner=my_id, max_ticks=10, ticks_left=250)
            sim.probe([[[0] * n], [[KF] + [0] * (n - 1)]] if my_idx == 0
                      else [[0] * n, [0] * n], watch=my_id)
        except Exception:
            pass
        warmed = True

    # ---- bookkeeping ----
    enemies = []
    mates = []
    for t in tanks:
        if not t.get("alive"):
            continue
        tid = int(t.get("id", -1))
        if tid == my_id:
            continue
        if my_team is not None and t.get("team") == my_team:
            mates.append(t)
        else:
            enemies.append(t)
    enemies.sort(key=lambda t: d2(me["x"], me["y"], t["x"], t["y"]))

    for t in tanks:
        tid = int(t.get("id", -1))
        x, y = float(t["x"]), float(t["y"])
        p = prev_seen.get(tid)
        if p is not None:
            dt = tick_i - p[2]
            if 1 <= dt <= 6:
                vx = (x - p[0]) / dt
                vy = (y - p[1]) / dt
                cap = 0.09 * S
                sp = math.hypot(vx, vy)
                if sp > cap:
                    vx *= cap / sp
                    vy *= cap / sp
                ov = vel.get(tid)
                if ov:
                    vx = 0.65 * vx + 0.35 * ov[0]
                    vy = 0.65 * vy + 0.35 * ov[1]
                vel[tid] = (vx, vy)
        prev_seen[tid] = (x, y, tick_i)

    # ---- goal selection ----
    goal = None
    kind = None
    if enemies:
        e = enemies[0]
        goal = (float(e["x"]), float(e["y"]))
        kind = "enemy"
    best_crate = None
    best_cd = 1e9
    for c in (obs.get("crates") or []):
        cd = d2(me["x"], me["y"], c["x"], c["y"])
        if cd < best_cd:
            best_cd, best_crate = cd, c
    if best_crate is not None:
        ed = d2(me["x"], me["y"], enemies[0]["x"], enemies[0]["y"]) if enemies else 1e9
        if best_cd < 5.0 * S and (not enemies or ed > 3.0 * S or best_cd < 1.5 * S):
            goal = (float(best_crate["x"]), float(best_crate["y"]))
            kind = "crate"
    if goal is None:
        goal = grid.center(((grid.W - 1) // 2, (grid.H - 1) // 2))
        kind = "roam"

    # ---- navigation ----
    mx, my, ma = float(me["x"]), float(me["y"]), float(me.get("angle", 0.0))
    nav = 0
    ed = d2(mx, my, enemies[0]["x"], enemies[0]["y"]) if enemies else 1e9
    too_close = kind == "enemy" and ed < PREF_MIN_RANGE * S
    far = kind == "enemy" and ed > PREF_MAX_RANGE * S

    src = grid.cell(mx, my)
    dst = grid.cell(*goal)
    if path_src != src or path_dst != dst or not path:
        p = grid.bfs(src, dst)
        path = p if p else [src]
        path_src, path_dst = src, dst
    while len(path) > 2 and d2(mx, my, *grid.center(path[1])) < 0.34 * S:
        path.pop(0)

    aim_goal = None
    if kind == "enemy" and enemies and ed < 4.5 * S:
        # face the enemy whenever the barrel already has a clear line of fire,
        # otherwise path-following keeps the muzzle pointed at a wall
        r0 = math.radians(ma)
        sx0 = mx + math.sin(r0) * 0.28125 * S
        sy0 = my - math.cos(r0) * 0.28125 * S
        tr0 = _trace(sx0, sy0, ang_between(sx0, sy0, enemies[0]["x"], enemies[0]["y"]),
                     0.09 * S, my_id)
        if tr0 is not None and tr0.get("hit_tank") == int(enemies[0]["id"]):
            aim_goal = goal
    if aim_goal is None:
        if too_close:
            aim_goal = goal
        elif len(path) >= 2:
            aim_goal = grid.center(path[1])
        else:
            aim_goal = goal

    bearing = ang_between(mx, my, aim_goal[0], aim_goal[1])
    da = dang(ma, bearing)

    if stuck_n > 0:
        stuck_n -= 1
        nav = (KL if stuck_dir < 0 else KR)
    else:
        if da < -TURN_DEADBAND:
            nav |= KL
        elif da > TURN_DEADBAND:
            nav |= KR
        if abs(da) < FWD_MAX_DEG and not too_close:
            nav |= KF
        elif too_close and abs(da) < 45.0:
            nav |= KB
    # our own fresh bullet kills us if we drive into it: suppress forward last
    if tick_i - last_fire_tick <= 1:
        nav &= ~KF

    # stuck detection
    if last_move is not None:
        moved = d2(mx, my, last_move[0], last_move[1])
        if (nav & KF) and moved < 0.02 * S:
            stuck_n += 1
            if stuck_n >= 5:
                stuck_dir = -stuck_dir if stuck_dir else 1
                stuck_n = 10
        elif moved > 0.05 * S:
            stuck_n = 0
    last_move = (mx, my)

    # ---- wall ahead? ----
    if (nav & KF) and first_wall_dist(mx, my, ma, S, my_id) < 0.62 * S:
        nav &= ~KF
        if da >= 0:
            nav |= KR
        else:
            nav |= KL

    # ---- threats & dodge ----
    nav_row = [0] * n
    nav_row[my_idx] = nav
    suppress = []
    if tick_i - last_fire_tick <= 1:
        suppress.append(0)
    if enemies and ed < 8.0 * S and abs(dang(ma, ang_between(mx, my, enemies[0]["x"], enemies[0]["y"]))) < 60.0:
        suppress.extend([0, 1])
    elif tick_i - last_fire_tick <= 1:
        suppress.append(1)

    move_seq = None
    threats = collect_threats(obs, me, my_id, S, t0 + 0.005)
    imminent = [t for t in threats if t[0] <= PROBE_THREAT_TICKS]
    if not imminent:
        for bl in (obs.get("bullets") or []):
            bx, by = float(bl["x"]), float(bl["y"])
            if d2(mx, my, bx, by) < 1.7 * S:
                if (mx - bx) * float(bl.get("vx", 0.0)) + (my - by) * float(bl.get("vy", 0.0)) > 0:
                    imminent.append((6, "近弹"))
                    break
    if imminent and time.monotonic() < t0 + PROBE_TIME_BUDGET:
        move_seq = dodge(nav, n, my_idx, my_id, sorted(set(suppress)), nav_row, t0 + PROBE_TIME_BUDGET)

    move_keys = move_seq[0] if move_seq else nav
    if move_seq and len(move_seq) > 1:
        pass

    # ---- exact post-drive pose ----
    pose = {"x": mx, "y": my, "angle": ma, "id": my_id}
    if enemies and time.monotonic() < t0 + 0.013:
        p2 = step_pose(move_keys, my_idx, n, my_id)
        if p2 is not None:
            pose = p2

    # ---- firing ----
    weapon = str(me.get("weapon") or "bullet")
    fire = False
    thought = "游走"
    if kind == "crate":
        thought = "追箱"
    elif imminent:
        thought = "躲弹"
    if enemies and time.monotonic() < deadline:
        eid = int(enemies[0]["id"])
        e0 = enemies[0]
        er = d2(pose["x"], pose["y"], e0["x"], e0["y"])
        e_bearing = ang_between(pose["x"], pose["y"], e0["x"], e0["y"])
        e_diff = abs(dang(float(pose.get("angle", 0.0)), e_bearing))

        if weapon == "bullet":
            equip = me.get("equipment")
            if equip and equip.get("kind") == "el_toro":
                fire = er < 1.1 * S and e_diff < 14.0 and not prev_fire_key
                thought = "冲锋" if fire else "接敌"
            else:
                live = int(me.get("live_bullets", 0) or 0)
                mx_b = int(me.get("max_bullets", 5) or 5)
                if live <= mx_b - RESERVE and (tick_i - last_fire_tick) >= 2:
                    sol = solve_bullet(pose["x"], pose["y"], float(pose.get("angle", 0.0)),
                                       enemies, my_id, S, deadline)
                    fire = sol is not None
                if fire:
                    thought = "开火"
                elif er < 6.0 * S:
                    thought = "瞄准"
        elif weapon == "laser":
            if e_diff < 45.0 and aim_laser({**me, **pose}, enemies, S) and not prev_fire_key:
                fire = True
                thought = "激光"
        elif weapon == "frag":
            f = me.get("my_frag")
            if f is not None and f.get("can_detonate", True):
                near = min((d2(f["x"], f["y"], e["x"], e["y"]) for e in enemies), default=9e9)
                if near < 1.5 * S and not prev_fire_key:
                    fire = True
                    thought = "引爆"
            elif not prev_fire_key and er < 5.0 * S and e_diff < 25.0:
                fire = True
                thought = "破片"
        elif weapon == "gatling":
            g = me.get("gatling") or {}
            if e_diff < 7.0 and er < 7.0 * S:
                fire = True
                thought = "扫射"
            elif g.get("warmup_left", 0) and e_diff < 30.0 and er < 7.0 * S:
                fire = True
                thought = "预热"
        elif weapon == "homing":
            if er < 5.0 * S and e_diff < 35.0 and not prev_fire_key:
                fire = True
                thought = "追踪"
        elif weapon == "remote":
            rc = me.get("my_rc_missile")
            if rc is not None:
                ra = float(rc.get("angle", 0.0))
                d = dang(ra, e_bearing)
                act["left"] = d < -4.0
                act["right"] = d > 4.0
                thought = "遥控"
            elif er < 4.0 * S and e_diff < 18.0 and not imminent and not prev_fire_key:
                if first_wall_dist(pose["x"], pose["y"], float(pose.get("angle", 0.0)), S, my_id) > 2.0 * S:
                    fire = True
                    thought = "遥控"
        elif weapon == "death_ray":
            dr = me.get("my_death_ray")
            if dr is None and er < 8.0 * S and e_diff < 32.0 and not imminent and not prev_fire_key:
                fire = True
                thought = "死光"
            elif dr is not None:
                thought = "死光"
        elif weapon == "mine":
            if int(me.get("mines_left", 0) or 0) > 0 and not prev_fire_key:
                behind = enemies and abs(dang(ang_between(mx, my, e0["x"], e0["y"]), ma)) > 100.0
                if (behind and er < 2.5 * S) or er < 1.1 * S:
                    fire = True
                    thought = "布雷"

    # never fire into a wall right in front of the muzzle (bounce-back suicide)
    if fire and first_wall_dist(float(pose.get("x", mx)), float(pose.get("y", my)),
                                float(pose.get("angle", ma)), S, my_id) < 0.20 * S:
        fire = False

    # never feed our own barrel while the fresh bullet is leaving
    if fire and (move_keys & KF):
        move_keys &= ~KF
        if enemies and time.monotonic() < t0 + 0.015:
            p2 = step_pose(move_keys, my_idx, n, my_id)
            if p2 is not None:
                pose = p2
                if weapon == "bullet" and not (me.get("equipment") or {}).get("kind") == "el_toro":
                    sol = solve_bullet(pose["x"], pose["y"], float(pose.get("angle", 0.0)),
                                       enemies, my_id, S, deadline)
                    fire = sol is not None

    if fire:
        last_fire_tick = tick_i
    prev_fire_key = fire

    # ---- output ----
    act["forward"] = bool(move_keys & KF)
    act["backward"] = bool(move_keys & KB)
    act["left"] = bool(move_keys & KL) or bool(act.get("left"))
    act["right"] = bool(move_keys & KR) or bool(act.get("right"))
    act["fire"] = bool(fire)

    if imminent and threats:
        act["thought"] = "躲弹"
    elif fire:
        act["thought"] = thought if thought != "游走" else "开火"
    else:
        act["thought"] = thought

    th = (act.get("thought") or "")[:8]
    if th != last_thought[0]:
        if tick_i - last_thought[1] >= 5:
            last_thought = (th, tick_i)
        else:
            th = None  # rate limited: omit the field instead of clearing it
    if th is None:
        act.pop("thought", None)
    else:
        act["thought"] = th

    # ---- team chat ----
    if my_team is not None and tick_i - last_say_tick >= 5:
        say = None
        for ev in (obs.get("events") or []):
            if ev.get("kind") == "crate_picked" and int(ev.get("picker", -1)) == my_id:
                say = "得箱"
            elif ev.get("kind") == "kill" and int(ev.get("owner", -1)) == my_id:
                say = "击毁"
        if say is None and tick_i == 0:
            say = "就位"
        elif say is None and enemies and tick_i % 50 == 25:
            e = enemies[0]
            b = ang_between(mx, my, e["x"], e["y"])
            say = "敌%s%d格" % (dir_name(b), max(1, int(round(d2(mx, my, e["x"], e["y"]) / S))))
        if say and say != last_say_text:
            act["say"] = say[:64]
            last_say_tick = tick_i
            last_say_text = say

    if DEBUG:
        print("t=%d wp=%.0f,%.0f fire=%s threats=%s" % (tick_i, aim_goal[0], aim_goal[1], fire, imminent),
              file=sys.stderr)
    return act


if __name__ == "__main__":
    main()
