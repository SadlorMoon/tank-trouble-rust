#!/usr/bin/env python3
"""EmberTank: pathfinding +弹道追踪开火 +预判躲弹 +全武器处理 +2v2队聊配合.

Pure stdlib. Echoes round/tick every reply. thought <=8 chars for audience.
"""
import json, math, os, sys, threading, time
from collections import deque

class SimMgr:
    """Optional sdk/sim.wasm exact-physics helper. Thread-initialised so the first-tick
    25ms budget is never spent on module compile; pure-Python geometry is the fallback."""
    def __init__(self):
        self.ready = False; self.sim = None; self.failed = False
        try:
            threading.Thread(target=self._init, daemon=True).start()
        except Exception:
            self.failed = True
    def _init(self):
        try:
            from sim_client import SimClient
            here = os.path.dirname(os.path.abspath(__file__))
            self.sim = SimClient(os.path.join(here, "sim.wasm"))
            self.ready = True
        except Exception:
            self.failed = True; self.ready = False
    def load(self, obs, shifts):
        if not self.ready or self.sim is None: return False
        try:
            o2 = dict(obs)
            tanks = []
            for t in (obs.get("tanks") or []):
                tc = dict(t)
                sh = shifts.get(int(t.get("id")))
                if sh is not None:
                    tc["x"] = sh[0]; tc["y"] = sh[1]
                tanks.append(tc)
            o2["tanks"] = tanks
            self.sim.load_obs(o2)
            return True
        except Exception:
            self.failed = True; self.ready = False; self.sim = None
            return False
    def trace(self, obs, shifts, sx, sy, ang, speed, owner, max_ticks=140):
        if not self.load(obs, shifts): return None
        return self.trace_only(sx, sy, ang, speed, owner, max_ticks)
    def trace_only(self, sx, sy, ang, speed, owner, max_ticks=140):
        if not self.ready or self.sim is None: return None
        try:
            dx, dy = dir_vec(ang)
            return self.sim.trace_bullet(sx, sy, dx * speed, dy * speed, owner=owner, max_ticks=max_ticks)
        except Exception:
            self.failed = True; self.ready = False; self.sim = None
            return None

def clamp(v, lo, hi): return lo if v < lo else hi if v > hi else v
def ang_norm(a): return a % 360.0
def ang_diff(a, b): return (a - b + 180.0) % 360.0 - 180.0
def dir_vec(a_deg):
    r = math.radians(a_deg); return math.sin(r), -math.cos(r)
def angle_to(x1, y1, x2, y2): return math.degrees(math.atan2(x2 - x1, -(y2 - y1))) % 360.0
def dist2(x1, y1, x2, y2):
    dx = x2 - x1; dy = y2 - y1; return dx * dx + dy * dy

class Bot:
    def __init__(self):
        self.round = None; self.tick = -1; self.prev_tick = -1
        self.prev_fire = False; self.last_shot = -99; self.last_pulse = -99
        self.prev_pos = {}; self.vel = {}; self.prev_alive = {}; self.vel_hist = {}
        self.maze_key = None; self.rects = []; self.segs = []; self.blocked = set()
        self.W = 0; self.H = 0; self.S = 128.0; self.unit = 2.56; self.thick = 0.0
        self.known_mines = []  # dicts x,y,owner,born_tick
        self.cur_target = None
        self.focus_id = None; self.focus_until = -1
        self.say_mines_mem = []  # (x,y,until)
        self.teammate_crate = None; self.teammate_crate_until = -1
        self.last_say = -99; self.last_thought = -99; self.thought_text = None
        self.say_queue = []  # pending say texts (prioritized, one per >=6 ticks)
        self.stuck_hist = []; self.unstuck_until = -1; self.unstuck_sign = 1
        self.toro_prev_phase = None; self.death_prev_phase = None
        self.flee_until = -1  # after mine drop / homing launch
        self.mine_last_seen = {}  # (rounded) -> tick first announced
        self.crate_claimed = None
        self.last_enemy_aim_danger = False
        self.target_pos_smooth = {}
        self.strafe_until = -1; self.strafe_sign = 1; self.last_strafe_end = -99; self.stationary_since = None
        self.flee_mode = None; self.flee_heading = 0.0
        self.post_until = -1; self.post_heading = 0.0
        self.hold_until = -1
        self.warn_until = -1; self.last_warn = -99
        self.sim_mgr = SimMgr()

    # ---------- maze ----------
    def build_maze(self, obs):
        m = obs.get("maze") or {}
        key = (m.get("width"), m.get("height"), m.get("scale"), len(m.get("walls") or []),
               (m.get("walls") or [[0]])[0][0] if m.get("walls") else 0)
        if key == self.maze_key: return
        self.maze_key = key
        self.W = int(m.get("width") or 0); self.H = int(m.get("height") or 0)
        self.S = float(m.get("scale") or 128.0); self.unit = self.S / 50.0
        self.thick = float(m.get("wall_thickness") or 0.0)
        half = self.thick / 2.0
        self.rects = []; self.segs = []; self.blocked = set()
        for w in (m.get("walls") or []):
            try: x1, y1, x2, y2 = map(float, w)
            except Exception: continue
            self.segs.append((x1, y1, x2, y2))
            self.rects.append((math.floor(min(x1, x2)) - half, math.floor(min(y1, y2)) - half,
                               math.floor(max(x1, x2)) + half, math.floor(max(y1, y2)) + half))
            if self.S > 0:
                gx1 = int(round(x1 / self.S)); gy1 = int(round(y1 / self.S))
                gx2 = int(round(x2 / self.S)); gy2 = int(round(y2 / self.S))
                if gx1 == gx2 and gy1 != gy2:
                    for gy in range(min(gy1, gy2), max(gy1, gy2)):
                        a = (gx1 - 1, gy); b = (gx1, gy)
                        self.blocked.add((a, b) if a < b else (b, a))
                elif gy1 == gy2 and gx1 != gx2:
                    for gx in range(min(gx1, gx2), max(gx1, gx2)):
                        a = (gx, gy1 - 1); b = (gx, gy1)
                        self.blocked.add((a, b) if a < b else (b, a))
        # wall occupancy grid (S/16 cells, filled by cell centre in rect expanded 0.20S)
        try:
            res = self.S / 16.0
            self.gw = max(1, self.W * 16); self.gh = max(1, self.H * 16)
            self.wall_grid = bytearray(self.gw * self.gh)
            mg = 0.20 * self.S
            for (rx1, ry1, rx2, ry2) in self.rects:
                gi1 = max(0, int(math.ceil((rx1 - mg) / res - 0.5))); gi2 = min(self.gw - 1, int(math.floor((rx2 + mg) / res - 0.5)))
                gj1 = max(0, int(math.ceil((ry1 - mg) / res - 0.5))); gj2 = min(self.gh - 1, int(math.floor((ry2 + mg) / res - 0.5)))
                for gj in range(gj1, gj2 + 1):
                    base = gj * self.gw
                    for gi in range(gi1, gi2 + 1):
                        self.wall_grid[base + gi] = 1
        except Exception:
            self.wall_grid = None
        self.known_mines = [mn for mn in self.known_mines if mn.get("round") == self.round]

    def cell_of(self, x, y):
        return (clamp(int(x // self.S), 0, self.W - 1), clamp(int(y // self.S), 0, self.H - 1))
    def cell_center(self, c): return ((c[0] + 0.5) * self.S, (c[1] + 0.5) * self.S)

    def bfs_path(self, start, goal, avoid=frozenset()):
        if self.W <= 0 or self.H <= 0: return [start, goal]
        W = self.W
        prev = {start: None}; q = deque([start])
        while q:
            c = q.popleft()
            if c == goal: break
            for nb in ((c[0] + 1, c[1]), (c[0] - 1, c[1]), (c[0], c[1] + 1), (c[0], c[1] - 1)):
                if not (0 <= nb[0] < W and 0 <= nb[1] < self.H): continue
                if nb in prev: continue
                e = (c, nb) if c < nb else (nb, c)
                if e in self.blocked: continue
                if nb in avoid and nb != goal: continue
                prev[nb] = c; q.append(nb)
        if goal not in prev: return None
        path = []; c = goal
        while c is not None:
            path.append(c); c = prev[c]
        path.reverse(); return path

    def waypoint_to(self, mx, my, tx, ty, avoid_cells=frozenset()):
        """Return (x,y) waypoint toward target point using grid BFS."""
        sc = self.cell_of(mx, my); gc = self.cell_of(tx, ty)
        path = self.bfs_path(sc, gc, avoid_cells) if avoid_cells else self.bfs_path(sc, gc)
        if path is None and avoid_cells: path = self.bfs_path(sc, gc)
        if not path: return (tx, ty)
        if len(path) == 1: return (tx, ty)
        for c in path[1:]:
            cx, cy = self.cell_center(c)
            if dist2(mx, my, cx, cy) > (0.42 * self.S) ** 2:
                return (cx, cy)
        cx, cy = self.cell_center(path[-1]); return (cx, cy)

    def point_in_wall(self, x, y, margin=0.0):
        for (x1, y1, x2, y2) in self.rects:
            if x1 - margin <= x <= x2 + margin and y1 - margin <= y <= y2 + margin: return True
        return False

    def seg_hits_wall(self, x1, y1, x2, y2):
        dx = x2 - x1; dy = y2 - y1
        for (rx1, ry1, rx2, ry2) in self.rects:
            tmin = 0.0; tmax = 1.0; ok = True
            if abs(dx) < 1e-12:
                if x1 < rx1 or x1 > rx2: ok = False
            else:
                ta = (rx1 - x1) / dx; tb = (rx2 - x1) / dx
                if ta > tb: ta, tb = tb, ta
                tmin = max(tmin, ta); tmax = min(tmax, tb)
            if ok:
                if abs(dy) < 1e-12:
                    if y1 < ry1 or y1 > ry2: ok = False
                else:
                    ta = (ry1 - y1) / dy; tb = (ry2 - y1) / dy
                    if ta > tb: ta, tb = tb, ta
                    tmin = max(tmin, ta); tmax = min(tmax, tb)
            if ok and tmin <= tmax and tmax >= 0.0 and tmin <= 1.0:
                # touching at endpoints only is fine-ish; require interior overlap
                if tmax > 0.001 and tmin < 0.999: return True
        return False

    def los_clear(self, x1, y1, x2, y2):
        return not self.seg_hits_wall(x1, y1, x2, y2)

    def ray_wall(self, x, y, dx, dy, maxd):
        best = maxd; axis = -1
        for (rx1, ry1, rx2, ry2) in self.rects:
            if dx > 1e-12: tx1 = (rx1 - x) / dx; tx2 = (rx2 - x) / dx
            elif dx < -1e-12: tx1 = (rx2 - x) / dx; tx2 = (rx1 - x) / dx
            else:
                if x < rx1 or x > rx2: continue
                tx1 = -1e18; tx2 = 1e18
            if dy > 1e-12: ty1 = (ry1 - y) / dy; ty2 = (ry2 - y) / dy
            elif dy < -1e-12: ty1 = (ry2 - y) / dy; ty2 = (ry1 - y) / dy
            else:
                if y < ry1 or y > ry2: continue
                ty1 = -1e18; ty2 = 1e18
            te = tx1 if tx1 > ty1 else ty1
            tx_ = tx2 if tx2 < ty2 else ty2
            if te < 1e-4 or te >= best or tx_ < te: continue
            best = te; axis = 0 if tx1 >= ty1 else 1
        return best, axis

    def trace_legs(self, x, y, dx, dy, speed, max_ticks):
        legs = []; remain = speed * max_ticks; elapsed = 0.0; cx, cy = x, y
        for _ in range(14):
            if remain <= 0: break
            tw, axis = self.ray_wall(cx, cy, dx, dy, remain)
            seg = tw if tw < remain else remain
            ex = cx + dx * seg; ey = cy + dy * seg
            legs.append((cx, cy, ex, ey, elapsed, elapsed + seg / speed if speed > 0 else elapsed))
            if axis < 0 or seg >= remain: break
            if axis == 0: dx = -dx
            else: dy = -dy
            cx = ex + dx * 0.02; cy = ey + dy * 0.02
            remain -= seg; elapsed += seg / speed if speed > 0 else 0.0
        return legs

    def seg_point_dist(self, x1, y1, x2, y2, px, py):
        dx = x2 - x1; dy = y2 - y1; L2 = dx * dx + dy * dy
        if L2 < 1e-12: return math.hypot(px - x1, py - y1), 0.0
        u = ((px - x1) * dx + (py - y1) * dy) / L2; u = clamp(u, 0.0, 1.0)
        return math.hypot(px - (x1 + dx * u), py - (y1 + dy * u)), u

    def trace_eval(self, sx, sy, ang, speed, max_ticks, targets, ignore_first_leg_self=None):
        """targets: list dict id,x,y,vx,vy,angle,r,shield_r,shield_impacts,is_self,is_team
        Returns dict(first_hit_id, first_kind, hit_time, legs, per_target={id:(dmin,time)})"""
        dx, dy = dir_vec(ang)
        legs = self.trace_legs(sx, sy, dx, dy, speed, max_ticks)
        per = {}
        S = self.S
        for tg in targets:
            # ellipse hit model in target frame: along semi 0.27S, lateral 0.20S
            best_en = 1e18; best_d = 1e18; best_t = None; leg_i_best = 0
            fwdx, fwdy = dir_vec(tg.get("angle", 0.0))
            rad = math.radians(tg.get("angle", 0.0))
            rgtx, rgty = math.cos(rad), math.sin(rad)
            for li, (x1, y1, x2, y2, t0, t1) in enumerate(legs):
                if tg.get("is_self") and ignore_first_leg_self is not None and li < ignore_first_leg_self:
                    continue
                seglen = math.hypot(x2 - x1, y2 - y1)
                u = 0.5; d = 1e18; tt = t0; tpx = tg["x"]; tpy = tg["y"]
                tvx = 0.0 if tg.get("is_self") else tg.get("vx", 0.0)
                tvy = 0.0 if tg.get("is_self") else tg.get("vy", 0.0)
                for _ in range(2):
                    tt = t0 + u * seglen / speed if speed > 0 else t0
                    tpx = tg["x"] + tvx * tt; tpy = tg["y"] + tvy * tt
                    d, u = self.seg_point_dist(x1, y1, x2, y2, tpx, tpy)
                bx = x1 + (x2 - x1) * u; by = y1 + (y2 - y1) * u
                rx = bx - tpx; ry = by - tpy
                along = rx * fwdx + ry * fwdy; lat = rx * rgtx + ry * rgty
                en = math.sqrt((along / (0.27 * S)) ** 2 + (lat / (0.20 * S)) ** 2) if S > 0 else 1e18
                if en < best_en:
                    best_en = en; best_d = d; best_t = t0 + u * seglen / speed if speed > 0 else t0; leg_i_best = li
            per[tg["id"]] = (best_en, best_t, leg_i_best, best_d)
        first = None; first_kind = None; first_t = None
        for tg in targets:
            en, tt, _li, d = per[tg["id"]]
            if tt is None: continue
            sr = tg.get("shield_r", 0.0); si = tg.get("shield_impacts", 0)
            if si > 0 and sr > tg["r"] and d <= sr:
                kind = "shield"; t_hit = tt
            elif en <= 1.0:
                kind = "body"; t_hit = tt
            else: continue
            if first_t is None or t_hit < first_t:
                first_t = t_hit; first = tg["id"]; first_kind = kind
        return {"first": first, "kind": first_kind, "time": first_t, "legs": legs, "per": per}

    def intercept_point(self, mx, my, tx, ty, tvx, tvy, speed, lead_scale=1.0):
        rx = tx - mx; ry = ty - my
        a = tvx * tvx + tvy * tvy - speed * speed
        b = 2.0 * (rx * tvx + ry * tvy); c = rx * rx + ry * ry
        t = None
        if abs(a) < 1e-9:
            if abs(b) > 1e-9 and -c / b > 0: t = -c / b
        else:
            disc = b * b - 4 * a * c
            if disc >= 0:
                sq = math.sqrt(disc)
                cand = [x for x in ((-b - sq) / (2 * a), (-b + sq) / (2 * a)) if x > 0]
                if cand: t = min(cand)
        if t is None: t = math.hypot(rx, ry) / speed if speed > 0 else 0.0
        t = clamp(t * lead_scale, 0.0, 120.0)
        return (tx + tvx * t, ty + tvy * t, t)

    # ---------- helpers ----------
    def steer(self, heading_target, throttle, heading):
        diff = ang_diff(heading_target, heading)
        left = diff < -3.5; right = diff > 3.5
        fwd = throttle > 0 and abs(diff) < 70.0
        rev = throttle < 0 and abs(diff) < 70.0
        return {"left": left, "right": right, "forward": fwd, "backward": rev}

    def move_toward_point(self, mx, my, heading, px, py, allow_reverse=True):
        d = angle_to(mx, my, px, py)
        dd = abs(ang_diff(d, heading))
        if allow_reverse and dd > 115.0 and math.hypot(px - mx, py - my) > 0.55 * self.S:
            return self.steer(ang_norm(d + 180.0), -1, heading), ang_norm(d + 180.0), -1
        return self.steer(d, 1, heading), d, 1

    def bfs_dist_field(self, start):
        dist = {start: 0}; q = deque([start])
        while q:
            c = q.popleft()
            for nb in ((c[0] + 1, c[1]), (c[0] - 1, c[1]), (c[0], c[1] + 1), (c[0], c[1] - 1)):
                if not (0 <= nb[0] < self.W and 0 <= nb[1] < self.H): continue
                if nb in dist: continue
                e = (c, nb) if c < nb else (nb, c)
                if e in self.blocked: continue
                dist[nb] = dist[c] + 1; q.append(nb)
        return dist

    def flee_from_point(self, mx, my, heading, px, py):
        mc = self.cell_of(px, py); myc = self.cell_of(mx, my)
        dm = self.bfs_dist_field(mc); dme = self.bfs_dist_field(myc)
        best = None; best_score = -1e18
        for c, dmiss in dm.items():
            sc = dmiss - 0.35 * dme.get(c, 99)
            if sc > best_score: best_score = sc; best = c
        if best is None: best = myc
        tx, ty = self.cell_center(best)
        avoid = frozenset({mc, (mc[0] + 1, mc[1]), (mc[0] - 1, mc[1]), (mc[0], mc[1] + 1), (mc[0], mc[1] - 1)})
        wp = self.waypoint_to(mx, my, tx, ty, avoid)
        return self.move_toward_point(mx, my, heading, wp[0], wp[1], True)[0]

    def behind_clear(self, mx, my, heading, dist):
        dx, dy = dir_vec(heading)
        return not self.point_in_wall(mx - dx * dist, my - dy * dist, 0.24 * self.S)

    def update_velocities(self, obs):
        tick = int(obs.get("tick") or 0)
        for t in (obs.get("tanks") or []):
            tid = int(t.get("id")); x = float(t.get("x")); y = float(t.get("y"))
            prev = self.prev_pos.get(tid)
            if prev is not None and self.prev_tick == tick - 1 and t.get("alive"):
                vx = x - prev[0]; vy = y - prev[1]
                sp = math.hypot(vx, vy)
                hist = self.vel_hist.setdefault(tid, [])
                hist.append((vx, vy))
                if len(hist) > 6: hist.pop(0)
                if sp > 0.24 * self.S:  # teleport / spawn: reset
                    self.vel[tid] = [0.0, 0.0]
                else:
                    ov = self.vel.get(tid, [0.0, 0.0])
                    # if direction roughly consistent, smooth; else follow new
                    if sp < 1e-6:
                        self.vel[tid] = [ov[0] * 0.4, ov[1] * 0.4]
                    elif ov[0] * vx + ov[1] * vy > 0:
                        self.vel[tid] = [0.65 * vx + 0.35 * ov[0], 0.65 * vy + 0.35 * ov[1]]
                    else:
                        self.vel[tid] = [vx, vy]
            self.prev_pos[tid] = (x, y)
        self.prev_tick = tick

    def make_target(self, t, is_self=False):
        tid = int(t.get("id")); v = self.vel.get(tid, [0.0, 0.0])
        eq = t.get("equipment")
        sr = 0.0; si = 0
        if isinstance(eq, dict) and eq.get("kind") == "shield":
            sr = float(eq.get("radius") or 0.0); si = int(eq.get("impacts_left") or 0)
        return {"id": tid, "x": float(t.get("x")), "y": float(t.get("y")), "vx": v[0], "vy": v[1],
                "angle": float(t.get("angle") or 0.0), "r": 0.26 * self.S,
                "shield_r": sr, "shield_impacts": si, "is_self": is_self,
                "team": t.get("team"), "raw": t}

    # ---------- danger ----------
    def compute_danger(self, obs, me, my_id, targets_by_id):
        """Return (points_by_tick list[22], static_segments, is_danger, nearest_threat_time)"""
        H = 28
        points = [[] for _ in range(H + 1)]
        static_segs = []
        bullet_segs = []
        best = (1e18, 999.0)  # dmin, tclose stationary
        mx = float(me["x"]); my = float(me["y"])
        S = self.S; unit = self.unit
        def add_trace(sx, sy, vx, vy, horizon, owner=None):
            nonlocal best
            sp = math.hypot(vx, vy)
            if sp < 1e-6 or horizon <= 0: return
            legs = self.trace_legs(sx, sy, vx / sp, vy / sp, sp, horizon)
            for li_, (x1, y1, x2, y2, t0, t1) in enumerate(legs):
                if t0 < 55.0: bullet_segs.append((x1, y1, x2, y2))
                d, u = self.seg_point_dist(x1, y1, x2, y2, mx, my)
                tclose = t0 + u * (t1 - t0)
                # ignore own freshly-fired bullet spawn proximity on first leg (moving away)
                if li_ == 0 and owner == my_id and tclose < 2.5 and (vx * (mx - sx) + vy * (my - sy)) < 0:
                    pass
                elif d < best[0]: best = (d, tclose)
                # sample integer ticks
                tt = max(0, int(math.ceil(t0)))
                while tt <= min(H, int(math.floor(t1))):
                    frac = (tt - t0) / (t1 - t0) if t1 > t0 else 0.0
                    points[tt].append((x1 + (x2 - x1) * frac, y1 + (y2 - y1) * frac))
                    tt += 1
        for b in (obs.get("bullets") or []):
            hz = min(int(b.get("ticks_left") or 45), 45)
            if hz <= 0: continue
            add_trace(float(b["x"]), float(b["y"]), float(b.get("vx") or 0), float(b.get("vy") or 0), hz, owner=b.get("owner"))
        team = me.get("team")
        proj_list = list(obs.get("projectiles") or [])
        # cap fragment traces (latency): nearest 14 fragments to me
        frags = [p for p in proj_list if p.get("kind") == "fragment"]
        if len(frags) > 14:
            frags_sorted = sorted(frags, key=lambda p: dist2(float(p["x"]), float(p["y"]), mx, my))[:14]
            keep_ids = set(id(p) for p in frags_sorted)
            proj_list = [p for p in proj_list if p.get("kind") != "fragment" or id(p) in keep_ids]
        for p in proj_list:
            kind = p.get("kind"); owner = p.get("owner")
            if kind == "remote": continue
            vx = float(p.get("vx") or 0); vy = float(p.get("vy") or 0)
            sp = math.hypot(vx, vy)
            if sp < 1e-6: continue
            dme = math.hypot(float(p["x"]) - mx, float(p["y"]) - my)
            if kind == "fragment" and dme > 5.0 * S: continue
            if kind in ("homing", "frag") and dme > 7.0 * S: continue
            hz = {"fragment": 18, "gatling": 30, "homing": 45, "frag": 40}.get(kind, 30)
            # armed homing targeting me: pure-pursuit curve vs stationary me
            homing_me = False
            if kind == "homing" and p.get("armed"):
                tanks = obs.get("tanks") or []
                dlist = [(math.hypot(float(p["x"]) - float(t["x"]), float(p["y"]) - float(t["y"])), t.get("id")) for t in tanks if t.get("alive")]
                if dlist and (p.get("target") == my_id or min(dlist)[1] == my_id) and dme < 5.0 * S:
                    homing_me = True
            if homing_me:
                px = float(p["x"]); py = float(p["y"]); pvx = vx; pvy = vy
                for tt in range(1, H + 1):
                    ddx = mx - px; ddy = my - py; dd = math.hypot(ddx, ddy) or 1.0
                    acc = 0.12 * unit
                    pvx += ddx / dd * acc; pvy += ddy / dd * acc
                    px += pvx; py += pvy
                    points[tt].append((px, py))
                    dnow = math.hypot(px - mx, py - my)
                    if dnow < best[0]: best = (dnow, float(tt))
            else:
                add_trace(float(p["x"]), float(p["y"]), vx, vy, hz, owner=owner)
        # beams: enemy aimers
        for a in (obs.get("aimers") or []):
            owner = a.get("owner")
            if owner == my_id: continue
            pts = a.get("points") or []
            for i in range(len(pts) - 1):
                x1, y1 = pts[i]; x2, y2 = pts[i + 1]
                d, _u = self.seg_point_dist(x1, y1, x2, y2, mx, my)
                if d < 0.34 * S:
                    static_segs.append((float(x1), float(y1), float(x2), float(y2)))
                    if d < best[0]: best = (d, 6.0)
        for dr in (obs.get("death_rays") or []):
            owner = dr.get("owner")
            if owner == my_id: continue
            ox, oy = dr.get("origin") or (0, 0)
            ang = float(dr.get("angle") or 0)
            end = dr.get("end")
            if end and (abs(end[0] - ox) > 1e-6 or abs(end[1] - oy) > 1e-6):
                ex, ey = float(end[0]), float(end[1])
            else:
                # death ray pierces interior walls; length ~650 units
                dx, dy = dir_vec(ang)
                L = 650.0 * unit
                ex = float(ox) + dx * L; ey = float(oy) + dy * L
            d, _u = self.seg_point_dist(float(ox), float(oy), ex, ey, mx, my)
            phase = dr.get("phase")
            tarr = 14.0 if phase == "charging" else 4.0
            if phase == "charging":
                # also check where I will be at firing time if I keep my velocity
                mv = self.vel.get(my_id, [0.0, 0.0])
                dfut, _u2 = self.seg_point_dist(float(ox), float(oy), ex, ey, mx + mv[0] * 15.0, my + mv[1] * 15.0)
                if d < 0.90 * S or dfut < 0.50 * S:
                    static_segs.append((float(ox), float(oy), ex, ey))
                    dd2 = min(d, dfut)
                    if dd2 < best[0]: best = (dd2, tarr)
            elif d < 0.36 * S:
                static_segs.append((float(ox), float(oy), ex, ey))
                if d < best[0]: best = (d, tarr)
        # enemy el_toro charging/running toward me: treat its run corridor as a beam danger
        for t in (obs.get("tanks") or []):
            if not t.get("alive") or int(t.get("id")) == my_id: continue
            if team is not None and t.get("team") == team: continue
            eq = t.get("equipment")
            if not (isinstance(eq, dict) and eq.get("kind") == "el_toro" and eq.get("phase") in ("charge", "running")): continue
            exx = float(t["x"]); eyy = float(t["y"])
            dx, dy = dir_vec(float(t.get("angle") or 0.0))
            ex2 = exx + dx * 3.2 * S; ey2 = eyy + dy * 3.2 * S
            d, _u = self.seg_point_dist(exx, eyy, ex2, ey2, mx, my)
            if d < 0.42 * S:
                static_segs.append((exx, eyy, ex2, ey2))
                if d < best[0]: best = (d, 10.0 if eq.get("phase") == "charge" else 5.0)
        danger = (best[0] < 0.40 * S and best[1] <= 38.0) or bool(static_segs)
        if static_segs and best[1] > 20: best = (best[0], 12.0)
        return points, static_segs, danger, best, bullet_segs

    def dodge_action(self, obs, me, heading, points, static_segs, goal_xy, bullet_segs=()):
        S = self.S; unit = self.unit
        mx = float(me["x"]); my = float(me["y"])
        fwd_sp = 4.0 * unit; rev_sp = 2.5 * unit
        cands = []
        base_dirs = [i * 22.5 for i in range(16)]
        for hd in base_dirs:
            for rev in (False, True):
                cands.append((hd, rev))
        cands.append((heading, False)); cands.append((heading, True))
        mine_pts = [(mn["x"], mn["y"]) for mn in self.known_mines]
        rel_segs = []
        best = None; best_score = 1e18; best_first = None
        H = 16
        has_grid = getattr(self, "wall_grid", None) is not None
        gw = getattr(self, "gw", 0); gh = getattr(self, "gh", 0); gres = S / 16.0 if S > 0 else 1.0
        wgrid = getattr(self, "wall_grid", None)
        for (move_hd, rev) in cands:
            face = ang_norm(move_hd + 180.0) if rev else move_hd
            ang = heading; x = mx; y = my; score = 0.0; blocked = 0
            for t in range(1, H + 1):
                diff = ang_diff(face, ang); ang = ang_norm(ang + clamp(diff, -10.0, 10.0))
                dx, dy = dir_vec(ang)
                sp = rev_sp if rev else fwd_sp
                sgn = -1.0 if rev else 1.0
                nx = x + dx * sp * sgn; ny = y + dy * sp * sgn
                if has_grid:
                    gi = int(nx // gres); gj = int(ny // gres)
                    if gi < 0 or gj < 0 or gi >= gw or gj >= gh or wgrid[gj * gw + gi]:
                        blocked += 1
                    else:
                        x = nx; y = ny
                elif self.point_in_wall(nx, ny, 0.20 * S):
                    blocked += 1
                else:
                    x = nx; y = ny
                # threat points at time t
                dmin = 1e18
                if t < len(points):
                    for (px, py) in points[t]:
                        d = math.hypot(px - x, py - y)
                        if d < dmin: dmin = d
                for (x1, y1, x2, y2) in static_segs:
                    d, _u = self.seg_point_dist(x1, y1, x2, y2, x, y)
                    if d < dmin: dmin = d
                if dmin < 0.55 * S:
                    pen = (0.55 * S - dmin)
                    score += pen * pen * (1.6 - 0.03 * t)
                pass
                for (mnx, mny) in mine_pts:
                    dd = math.hypot(mnx - x, mny - y)
                    if dd < 0.55 * S:
                        score += (0.55 * S - dd) ** 2 * 2.0
            score += blocked * (0.45 * S) ** 2 * 1.5
            if goal_xy is not None:
                score += 0.015 * dist2(x, y, goal_xy[0], goal_xy[1]) * 0.01
            if score < best_score:
                best_score = score; best = (move_hd, rev, face)
        if best is None:
            return {"left": False, "right": False, "forward": True, "backward": False}
        move_hd, rev, face = best
        diff = ang_diff(face, heading)
        act = {"left": diff < -3.5, "right": diff > 3.5,
               "forward": (not rev) and abs(diff) < 80.0,
               "backward": rev and abs(diff) < 80.0}
        return act

    # ---------- say / thought ----------
    def queue_say(self, text):
        if self.say_team is None: return
        if text not in self.say_queue: self.say_queue.append(text[:64])
    def pop_say(self):
        if self.say_team is None or not self.say_queue: return None
        if self.tick - self.last_say < 6: return None
        self.last_say = self.tick
        return self.say_queue.pop(0)

    def parse_team_msgs(self, obs):
        for msg in (obs.get("team_msgs") or []):
            txt = str(msg.get("text") or "").strip()
            if not txt: continue
            if txt.startswith("T") and txt[1:].isdigit():
                self.focus_id = int(txt[1:]); self.focus_until = self.tick + 150
            elif txt.startswith("A") and txt[1:].isdigit():
                self.focus_id = int(txt[1:]); self.focus_until = self.tick + 80
            elif txt.startswith("M") and "," in txt:
                try:
                    a, b = txt[1:].split(",", 1); x = float(a); y = float(b)
                    self.say_mines_mem.append((x, y, self.tick + 600))
                    self.known_mines.append({"x": x, "y": y, "owner": -9, "round": self.round})
                except Exception: pass
            elif txt.startswith("C") and "," in txt:
                try:
                    a, b = txt[1:].split(",", 1)
                    self.teammate_crate = (float(a), float(b)); self.teammate_crate_until = self.tick + 200
                except Exception: pass
            elif txt.startswith("W") and txt[1:].isdigit():
                self.warn_until = self.tick + 12

    # ---------- main decide ----------
    def decide(self, obs):
        t0 = time.perf_counter()
        me = obs.get("me") or {}
        my_id = int(obs.get("my_id", me.get("id", 0)))
        tick = int(obs.get("tick") or 0); self.tick = tick
        rnd = obs.get("round")
        if rnd != self.round:
            self.round = rnd; self.prev_pos = {}; self.vel = {}; self.vel_hist = {}; self.prev_tick = -1; self.strafe_until = -1; self.stationary_since = None
            self.known_mines = []; self.cur_target = None; self.focus_id = None; self.focus_until = -1
            self.say_mines_mem = []; self.teammate_crate = None; self.last_say = -99; self.last_thought = -99
            self.thought_text = None; self.say_queue = []; self.stuck_hist = []; self.unstuck_until = -1
            self.flee_until = -1; self.mine_last_seen = {}; self.crate_claimed = None
            self.toro_prev_phase = None; self.death_prev_phase = None; self.last_shot = -99; self.last_pulse = -99; self.post_until = -1; self.hold_until = -1; self.warn_until = -1; self.last_warn = -99
            self.maze_key = None
        self.build_maze(obs)
        S = self.S; unit = self.unit
        self.say_team = me.get("team")
        self.parse_team_msgs(obs)
        self.update_velocities(obs)
        phase = obs.get("phase") or "playing"
        tanks = obs.get("tanks") or []
        alive_me = bool(me.get("alive"))
        my_team = me.get("team")
        enemies_raw = [t for t in tanks if t.get("alive") and int(t.get("id")) != my_id and (my_team is None or t.get("team") != my_team)]
        mates_raw = [t for t in tanks if t.get("alive") and int(t.get("id")) != my_id and my_team is not None and t.get("team") == my_team]
        act = {"forward": False, "backward": False, "left": False, "right": False, "fire": False}
        thought = None
        if not alive_me:
            self.prev_fire = False
            return act, None, None
        if not enemies_raw or phase != "playing":
            # Aftermath / no enemies: bullets still fly and can flip the score. Only dodge.
            self.prev_fire = False
            try:
                pts_, segs_, dang_, _bst, bsegs_ = self.compute_danger(obs, me, my_id, {})
                if dang_:
                    dact = self.dodge_action(obs, me, float(me.get("angle") or 0.0), pts_, segs_, None, bsegs_)
                    return {"forward": bool(dact.get("forward")), "backward": bool(dact.get("backward")),
                            "left": bool(dact.get("left")), "right": bool(dact.get("right")), "fire": False}, "避弹", None
            except Exception:
                pass
            return act, None, None
        mx = float(me["x"]); my = float(me["y"]); heading = float(me["angle"] or 0.0)
        weapon = me.get("weapon") or "bullet"
        equip = me.get("equipment")
        equip_kind = equip.get("kind") if isinstance(equip, dict) else None
        equip_phase = equip.get("phase") if isinstance(equip, dict) else None
        control_locked = bool(me.get("control_locked"))
        # track mines seen (visible) into memory; announce new ones
        for mn in (obs.get("mines") or []):
            try:
                mnx = float(mn["x"]); mny = float(mn["y"]); owner = int(mn.get("owner", -1))
            except Exception: continue
            found = None
            for km in self.known_mines:
                if math.hypot(km["x"] - mnx, km["y"] - mny) < 0.30 * S: found = km; break
            if found is None:
                self.known_mines.append({"x": mnx, "y": mny, "owner": owner, "round": rnd})
                if my_team is not None:
                    self.queue_say(f"M{mnx:.0f},{mny:.0f}")
            else:
                found["x"] = mnx; found["y"] = mny
        # remove mines that detonated this tick
        for ev_ in (obs.get("events") or []):
            if ev_.get("kind") == "detonated" and ev_.get("weapon") == "mine":
                exx = float(ev_.get("x") or 0); eyy = float(ev_.get("y") or 0)
                self.known_mines = [km for km in self.known_mines if math.hypot(km["x"] - exx, km["y"] - eyy) > 0.6 * S]
        self.known_mines = self.known_mines[-24:]
        # target selection with hysteresis
        targets_raw = {}
        for t in tanks:
            if t.get("alive"): targets_raw[int(t.get("id"))] = self.make_target(t, is_self=(int(t.get("id")) == my_id))
        def team_score(t):
            d = math.hypot(float(t["x"]) - mx, float(t["y"]) - my)
            if mates_raw:
                dm = min(math.hypot(float(t["x"]) - float(mt["x"]), float(t["y"]) - float(mt["y"])) for mt in mates_raw)
                d += 0.6 * dm
            return d
        chosen = None
        if self.focus_id is not None and tick <= self.focus_until:
            for t in enemies_raw:
                if int(t.get("id")) == self.focus_id: chosen = t; break
        if chosen is None:
            if self.cur_target is not None:
                cur = None
                for t in enemies_raw:
                    if int(t.get("id")) == self.cur_target: cur = t; break
                if cur is not None:
                    best = min(enemies_raw, key=team_score)
                    if team_score(best) < team_score(cur) - 0.7 * S:
                        chosen = best
                    else:
                        chosen = cur
            if chosen is None:
                chosen = min(enemies_raw, key=team_score)
        if chosen is not None:
            cid = int(chosen.get("id"))
            if self.cur_target is not None and cid != self.cur_target and my_team is not None:
                self.queue_say(f"T{cid}")
            if cid != self.cur_target:
                self.cur_target = cid
            if my_team is not None and (tick <= 1 or tick % 150 == 0):
                self.queue_say(f"T{cid}")
            # warn a teammate whom an enemy is already lined up on
            if my_team is not None and mates_raw and tick - self.last_warn >= 40:
                for _et2 in enemies_raw:
                    _warned = False
                    for _mt in mates_raw:
                        _aux = float(_et2["x"]); _auy = float(_et2["y"])
                        _mxx = float(_mt["x"]); _myy = float(_mt["y"])
                        if math.hypot(_aux - _mxx, _auy - _myy) > 3.2 * S: continue
                        _to_m = angle_to(_aux, _auy, _mxx, _myy)
                        if abs(ang_diff(_to_m, float(_et2.get("angle") or 0.0))) <= 6.0 and not self.seg_hits_wall(_aux, _auy, _mxx, _myy):
                            self.queue_say(f"W{int(_mt.get('id'))}")
                            self.last_warn = tick; _warned = True; break
                    if _warned: break
        et = targets_raw.get(int(chosen.get("id"))) if chosen else None
        target_tanks = [tg for tg in targets_raw.values()]
        # toro / death charge start announcements
        if equip_phase == "charge" and self.toro_prev_phase != "charge" and chosen is not None and my_team is not None:
            self.queue_say(f"A{int(chosen.get('id'))}")
        self.toro_prev_phase = equip_phase
        # ---------- locked states ----------
        my_rc = me.get("my_rc_missile")
        my_frag = me.get("my_frag")
        if control_locked or my_rc:
            if my_rc and et is not None:
                # steer missile: pure pursuit on velocity direction
                mvx = float(my_rc.get("vx") or 0); mvy = float(my_rc.get("vy") or 0)
                msp = math.hypot(mvx, mvy) or (4.5 * unit)
                vel_ang = math.degrees(math.atan2(mvx, -mvy))
                mxx = float(my_rc.get("x")); myy = float(my_rc.get("y"))
                ix, iy, _tt = self.intercept_point(mxx, myy, et["x"], et["y"], et["vx"], et["vy"], msp, 0.85)
                want = angle_to(mxx, myy, ix, iy)
                # wall urgency: if wall close ahead, steer harder toward want
                dx, dy = dir_vec(vel_ang)
                tw, _ax = self.ray_wall(mxx, myy, dx, dy, 1.2 * S)
                diff = ang_diff(want, vel_ang)
                thresh = 4.0 if tw < 0.7 * S else 7.0
                act = {"forward": False, "backward": False, "left": diff < -thresh, "right": diff > thresh, "fire": False}
                thought = "遥控弹"
            else:
                act = {"forward": False, "backward": False, "left": False, "right": False, "fire": False}
                thought = "蓄力中"
            self.prev_fire = False
            return act, thought, self.pop_say()
        # ---------- danger ----------
        points, static_segs, danger, (bd, bt), bullet_segs = self.compute_danger(obs, me, my_id, targets_raw)
        homing_threat = None
        for p in (obs.get("projectiles") or []):
            if p.get("kind") == "homing" and p.get("owner") != my_id and p.get("armed"):
                if p.get("target") == my_id:
                    homing_threat = p; break
                _dl = [(math.hypot(float(p["x"]) - float(t["x"]), float(p["y"]) - float(t["y"])), t.get("id")) for t in (obs.get("tanks") or []) if t.get("alive")]
                if _dl and min(_dl)[1] == my_id:
                    homing_threat = p; break
        # avoid known mines in danger check: if I am near a non-own(?) mine, treat cells via dodge mine penalty when close
        mine_danger = False
        for km in self.known_mines:
            if math.hypot(km["x"] - mx, km["y"] - my) < 0.45 * S:
                mine_danger = True; break
        # ---------- common enemy geometry ----------
        ex = float(et["x"]); ey = float(et["y"]); evx = et["vx"]; evy = et["vy"]
        d_enemy = math.hypot(ex - mx, ey - my)
        bullet_speed = 4.5 * unit
        # ---------- helper closures ----------
        def chase_act(tx, ty, allow_reverse=True):
            cells = set()
            for km in self.known_mines:
                cx0, cy0 = self.cell_of(km["x"], km["y"])
                for ddx in (-1, 0, 1):
                    for ddy in (-1, 0, 1):
                        cells.add((cx0 + ddx, cy0 + ddy))
            avoid = frozenset(cells)
            wp = self.waypoint_to(mx, my, tx, ty, avoid)
            a, _hd, _th = self.move_toward_point(mx, my, heading, wp[0], wp[1], allow_reverse)
            return a, wp
        def face_enemy_act(throttle, aim_ang):
            return self.steer(aim_ang, throttle, heading)
        def verified_bullet_shot(aim_speed=None, allow_shield=True):
            """Try current & +-10 angles. Return (angle, eval) or None."""
            if aim_speed is None: aim_speed = bullet_speed
            # --- sim.wasm exact trace: shift enemy to intercept point, trace exact bounces ---
            # NOTE: sim trace_bullet shield handling is unreliable (own-shield spawn jitter); skip sim when shields are up.
            _my_eq = me.get("equipment")
            _my_sr = float(_my_eq.get("radius") or 0.0) if isinstance(_my_eq, dict) and _my_eq.get("kind") == "shield" else 0.0
            _enemy_shielded = any((not tg.get("is_self")) and tg.get("shield_impacts", 0) > 0 and tg.get("shield_r", 0.0) > 0.25 * S for tg in target_tanks)
            if self.sim_mgr.ready and aim_speed == bullet_speed and chosen is not None and _my_sr <= 0.25 * S and not _enemy_shielded and (time.perf_counter() - t0) < 0.010:
                enemy_ids = {int(t.get("id")) for t in enemies_raw}
                sim_evaluated = False
                _ix0, _iy0, _tt0 = self.intercept_point(mx, my, ex, ey, evx, evy, bullet_speed)
                if self.point_in_wall(_ix0, _iy0, 0.05 * S): _ix0, _iy0 = ex, ey
                _shifts = {int(chosen.get("id")): (_ix0, _iy0)}
                for tg in target_tanks:
                    if tg["id"] == my_id or tg["id"] in _shifts: continue
                    _shifts[tg["id"]] = (tg["x"] + tg.get("vx", 0.0) * _tt0, tg["y"] + tg.get("vy", 0.0) * _tt0)
                _loaded = self.sim_mgr.load(obs, _shifts)
                for variant in (heading, ang_norm(heading - 10.0), ang_norm(heading + 10.0)):
                    if not _loaded: break
                    mdx, mdy = dir_vec(variant)
                    sx = mx + mdx * 0.28125 * S; sy = my + mdy * 0.28125 * S
                    tr = self.sim_mgr.trace_only(sx, sy, variant, bullet_speed, my_id, 140)
                    if not tr or not tr.get("ok"): continue
                    sim_evaluated = True
                    hit = tr.get("hit_tank"); ticks = tr.get("ticks") or 999
                    if hit is None or hit == my_id or hit not in enemy_ids: continue
                    if ticks > 70: continue
                    if tr.get("hit_shield"):
                        if d_enemy < 1.6 * S: continue
                        return (variant, {"time": ticks, "sim": True, "first": hit})
                    # intersection with pure-geometry gates (ellipse margin, bounce limit, self-return)
                    evp = self.trace_eval(sx, sy, variant, bullet_speed, 130, target_tanks, ignore_first_leg_self=1)
                    if evp["first"] not in enemy_ids: continue
                    _enp = evp["per"][hit][0]
                    if _enp > 0.88: continue
                    if evp["per"][hit][2] > 1: continue
                    _sp = evp["per"].get(my_id)
                    if _sp is not None and _sp[0] <= 1.0 and _sp[1] is not None and _sp[1] < 32.0: continue
                    if _sp is not None and len(_sp) > 3 and _sp[1] is not None and _sp[3] < 0.50 * S and _sp[1] < 55.0: continue
                    esp2 = math.hypot(evx, evy)
                    if esp2 > 0.02 * S and ticks > 14:
                        hist = self.vel_hist.get(int(chosen.get("id")), [])
                        unstable = False
                        for (hv_x, hv_y) in hist[-4:]:
                            hs = math.hypot(hv_x, hv_y)
                            if hs > 0.02 * S and esp2 > 1e-6:
                                if (hv_x * evx + hv_y * evy) / (hs * esp2) < 0.77: unstable = True; break
                        if unstable: continue
                        try:
                            ec = self.cell_of(ex, ey); mc = self.cell_of(mx, my)
                            epath = self.bfs_path(ec, mc)
                            if epath and len(epath) >= 2:
                                vel_ang = math.degrees(math.atan2(evx, -evy))
                                pts = [(ex, ey)] + [self.cell_center(c) for c in epath[1:]] + [(mx, my)]
                                straight_rem = 0.0; bad = False
                                for i in range(len(pts) - 1):
                                    seg_ang = angle_to(pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1])
                                    seg_len = math.hypot(pts[i + 1][0] - pts[i][0], pts[i + 1][1] - pts[i][1])
                                    if abs(ang_diff(seg_ang, vel_ang)) > 35.0:
                                        bad = (i == 0 and seg_len < 0.2 * S); break
                                    straight_rem += seg_len
                                    if i + 1 < len(pts) - 1:
                                        nxt_ang = angle_to(pts[i + 1][0], pts[i + 1][1], pts[i + 2][0], pts[i + 2][1])
                                        if abs(ang_diff(nxt_ang, vel_ang)) > 35.0: break
                                if not bad and esp2 > 0 and straight_rem < esp2 * ticks * 0.9: continue
                        except Exception:
                            pass
                    return (variant, {"time": ticks, "sim": True, "first": hit})
                if sim_evaluated:
                    return None
            shots = []
            for variant in (heading, ang_norm(heading - 10.0), ang_norm(heading + 10.0)):
                mdx, mdy = dir_vec(variant)
                sx = mx + mdx * 0.28125 * S; sy = my + mdy * 0.28125 * S
                tgts = []
                for tg in target_tanks:
                    tgts.append(tg)
                ev = self.trace_eval(sx, sy, variant, aim_speed, 130, tgts, ignore_first_leg_self=1)
                shots.append((variant, ev))
            for variant, ev in shots:
                if ev["first"] is None: continue
                ft = targets_raw.get(ev["first"])
                if ft is None: continue
                if ft.get("is_self"): continue
                if ft["team"] == my_team and my_team is not None: continue
                if ev["time"] is not None and ev["time"] > 110: continue
                # own-bullet return safety (if the shot misses, a fast return is deadly)
                self_per = ev["per"].get(my_id)
                if self_per is not None and self_per[0] <= 1.0 and self_per[1] is not None:
                    if self_per[1] < 32.0: continue
                if self_per is not None and len(self_per) > 3 and self_per[1] is not None and self_per[3] < 0.50 * S and self_per[1] < 55.0:
                    continue
                # bank shot whose first wall is very close to the muzzle returns too near the shooter
                hit_leg = ev["per"][ev["first"]][2] if ev["first"] in ev["per"] else 0
                if hit_leg >= 1 and ev["legs"]:
                    l0 = ev["legs"][0]
                    if math.hypot(l0[2] - l0[0], l0[3] - l0[1]) < 0.90 * S: continue
                if ev["kind"] == "shield":
                    if not allow_shield: continue
                    _en, _tt, _li, dd = ev["per"][ev["first"]]
                    sr = ft.get("shield_r", 0.0)
                    if d_enemy < 1.6 * S and dd < 0.75 * sr: continue
                    if sr <= 0.30 * S and d_enemy < 1.2 * S: continue
                    return (variant, ev)
                # body hit on enemy: require margin under ellipse model
                en_hit = ev["per"][ev["first"]][0]
                if en_hit > 0.88: continue
                if ev["per"][ev["first"]][2] > 1: continue  # at most one bounce: long traces diverge at corners
                if self_per is not None and self_per[0] <= 1.0 and self_per[1] is not None and self_per[1] < 45.0 and en_hit > 0.65: continue
                enemy_speed = math.hypot(et["vx"], et["vy"]) if et else 0.0
                if ev["time"] is not None and ev["time"] > 65 and enemy_speed > 0.015 * S: continue
                # velocity-stability: do not trust long leads on a turning target
                if enemy_speed > 0.02 * S and ev["time"] is not None and ev["time"] > 14 and en_hit > 0.55:
                    hist = self.vel_hist.get(int(chosen.get("id")), []) if chosen else []
                    unstable = False
                    for (hv_x, hv_y) in hist[-4:]:
                        hs = math.hypot(hv_x, hv_y)
                        if hs > 0.02 * S and enemy_speed > 1e-6:
                            cosang = (hv_x * et["vx"] + hv_y * et["vy"]) / (hs * enemy_speed)
                            if cosang < 0.77: unstable = True; break
                    if unstable: continue
                # straight-path gate: enemy must keep going straight until bullet arrives
                if enemy_speed > 0.02 * S and ev["time"] is not None and ev["time"] > 12 and en_hit > 0.50 and chosen is not None:
                    try:
                        ec = self.cell_of(ex, ey); mc = self.cell_of(mx, my)
                        epath = self.bfs_path(ec, mc)
                        if epath and len(epath) >= 2:
                            vel_ang = math.degrees(math.atan2(et["vx"], -et["vy"]))
                            pts = [(ex, ey)] + [self.cell_center(c) for c in epath[1:]] + [(mx, my)]
                            straight_rem = 0.0; bad = False
                            for i in range(len(pts) - 1):
                                seg_ang = angle_to(pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1])
                                seg_len = math.hypot(pts[i + 1][0] - pts[i][0], pts[i + 1][1] - pts[i][1])
                                if abs(ang_diff(seg_ang, vel_ang)) > 35.0:
                                    bad = (i == 0 and seg_len < 0.2 * S)
                                    break
                                straight_rem += seg_len
                                if i + 1 < len(pts) - 1:
                                    nxt_ang = angle_to(pts[i + 1][0], pts[i + 1][1], pts[i + 2][0], pts[i + 2][1])
                                    if abs(ang_diff(nxt_ang, vel_ang)) > 35.0: break
                            if not bad and straight_rem < enemy_speed * ev["time"] * 0.9:
                                continue
                    except Exception:
                        pass
                return (variant, ev)
            return None
        # ---------- weapon handlers ----------
        fire = False; thought_txt = "追敌"
        move_act = None
        handled_fire_pulse = False
        los_enemy = self.los_clear(mx, my, ex, ey)
        live_bullets = int(me.get("live_bullets") or 0)
        gat = me.get("gatling") or {}
        # ----- el_toro ready: fire key triggers toro, NOT bullet -----
        toro_ready = (equip_kind == "el_toro" and equip_phase == "ready")
        if toro_ready:
            if getattr(self, "toro_ready_since", None) is None: self.toro_ready_since = tick
        else:
            self.toro_ready_since = None
        def toro_trigger_ok(desperate=False):
            # enemy predicted at charge end (+10)
            px = ex + evx * 10.0; py = ey + evy * 10.0
            dx, dy = dir_vec(heading)
            proj = (px - mx) * dx + (py - my) * dy
            perp = abs(-(px - mx) * dy + (py - my) * dx)
            max_proj = 3.4 * S if desperate else 3.1 * S
            max_perp = 0.62 * S if desperate else 0.42 * S
            if not (0.8 * S <= proj <= max_proj): return False
            if perp > max_perp: return False
            tw, _ax = self.ray_wall(mx, my, dx, dy, 4.5 * S)
            if tw < proj + 0.3 * S: return False
            sp = math.hypot(evx, evy)
            # perpendicular velocity component wrt heading ray
            perp_v = abs(-evx * dy + evy * dx)
            toward_me = -(evx * dx + evy * dy)  # >0 if moving opposite heading (toward me when facing enemy)
            if desperate:
                pass  # holding toro forever means no weapon at all; charge anyway
            elif perp_v > 0.055 * S and not (toward_me > 0.03 * S and perp_v < 0.075 * S): return False
            if not desperate and sp > 0.02 * S and perp_v > 0.068 * S: return False
            # teammate in front corridor?
            for mt in mates_raw:
                txx = float(mt["x"]) - mx; tyy = float(mt["y"]) - my
                pr = txx * dx + tyy * dy; pe = abs(-txx * dy + tyy * dx)
                if 0.2 * S < pr < tw and pe < 0.38 * S: return False
            return True
        # ----- frag in flight: manual detonate -----
        if my_frag and et is not None:
            fx = float(my_frag["x"]); fy = float(my_frag["y"])
            d_frag_enemy = math.hypot(fx - ex, fy - ey)
            d_frag_me = math.hypot(fx - mx, fy - my)
            teammate_clear = all(math.hypot(float(mt["x"]) - fx, float(mt["y"]) - fy) > 1.0 * S for mt in mates_raw)
            if d_frag_enemy < 0.55 * S and d_frag_me > 1.5 * S and teammate_clear and not self.prev_fire:
                fire = True; handled_fire_pulse = True; thought_txt = "破片引爆"
                self.last_pulse = tick
            # movement: keep away from explosion zone, face enemy at range
            if d_enemy < 1.8 * S:
                a, _wp = chase_act(ex, ey)  # will reposition below
                aim = angle_to(mx, my, ex, ey)
                th = -1 if self.behind_clear(mx, my, heading, 0.9 * S) else 0
                move_act = face_enemy_act(th, aim)
            else:
                aim = angle_to(mx, my, ex, ey)
                move_act = face_enemy_act(0, aim)
            thought_txt = thought_txt if handled_fire_pulse else "破片弹"
        elif weapon == "laser":
            aimer = me.get("my_aimer")
            if not aimer:
                for a in (obs.get("aimers") or []):
                    if a.get("owner") == my_id: aimer = a.get("points"); break
            # enemy future in ~7 ticks
            fx7 = ex + evx * 7.0; fy7 = ey + evy * 7.0
            d_aim = 1e18
            mate_on_line = False
            if aimer and len(aimer) >= 2:
                for i in range(len(aimer) - 1):
                    dd, _u = self.seg_point_dist(float(aimer[i][0]), float(aimer[i][1]), float(aimer[i + 1][0]), float(aimer[i + 1][1]), fx7, fy7)
                    d_aim = min(d_aim, dd)
                for mt in mates_raw:
                    for i in range(len(aimer) - 1):
                        dd, _u = self.seg_point_dist(float(aimer[i][0]), float(aimer[i][1]), float(aimer[i + 1][0]), float(aimer[i + 1][1]), float(mt["x"]), float(mt["y"]))
                        if dd < 0.30 * S: mate_on_line = True; break
            # desired angle candidates
            ix, iy, _tt = self.intercept_point(mx, my, ex, ey, evx, evy, 1e9, 0.0)  # dummy
            direct_ang = angle_to(mx, my, ex + evx * 7.0, ey + evy * 7.0)
            cand_angs = [(abs(ang_diff(direct_ang, heading)), direct_ang)]
            if not los_enemy and d_enemy < 7.0 * S:
                fpx = ex + evx * 7.0; fpy = ey + evy * 7.0
                for (x1, y1, x2, y2) in self.segs:
                    if abs(x1 - x2) < 1e-6:  # vertical
                        mrx = 2.0 * x1 - fpx; mry = fpy
                        if abs(mrx - mx) < 1e-6: continue
                        by = my + (mry - my) * (x1 - mx) / (mrx - mx)
                        if min(y1, y2) - 0.3 * S <= by <= max(y1, y2) + 0.3 * S:
                            ca = angle_to(mx, my, mrx, mry); cand_angs.append((abs(ang_diff(ca, heading)), ca))
                    elif abs(y1 - y2) < 1e-6:
                        mry = 2.0 * y1 - fpy; mrx = fpx
                        if abs(mry - my) < 1e-6: continue
                        bx = mx + (mrx - mx) * (y1 - my) / (mry - my)
                        if min(x1, x2) - 0.3 * S <= bx <= max(x1, x2) + 0.3 * S:
                            ca = angle_to(mx, my, mrx, mry); cand_angs.append((abs(ang_diff(ca, heading)), ca))
            desired = min(cand_angs)[1] if cand_angs else direct_ang
            if aimer and d_aim <= 0.20 * S and not mate_on_line and not self.prev_fire and tick - self.last_pulse >= 3:
                fire = True; handled_fire_pulse = True; self.last_pulse = tick; self.last_shot = tick; thought_txt = "激光"
                move_act = face_enemy_act(0, heading)
            elif los_enemy:
                th = 0
                if d_enemy > 3.5 * S: th = 1
                elif d_enemy < 1.8 * S and self.behind_clear(mx, my, heading, 0.9 * S): th = -1
                move_act = face_enemy_act(th, desired)
                thought_txt = "激光瞄"
            else:
                move_act, _wp = chase_act(ex, ey); thought_txt = "追敌"
        elif weapon == "gatling":
            gspeed = 5.5 * unit
            ix, iy, tt = self.intercept_point(mx, my, ex, ey, evx, evy, gspeed)
            desired = angle_to(mx, my, ix, iy)
            diff = abs(ang_diff(desired, heading))
            mate_block = False
            for mt in mates_raw:
                ma = angle_to(mx, my, float(mt["x"]), float(mt["y"]))
                if abs(ang_diff(ma, desired)) < 14.0 and math.hypot(float(mt["x"]) - mx, float(mt["y"]) - my) < d_enemy + 0.4 * S:
                    mate_block = True; break
            spraying = los_enemy and diff < 26.0 and d_enemy < 5.5 * S and not mate_block and int(gat.get("shots_left") or 0) > 0
            warming = los_enemy and diff < 52.0 and d_enemy < 6.5 * S and not mate_block and int(gat.get("shots_left") or 0) > 0
            fire = bool(spraying or warming)
            thought_txt = "加特林" if fire else "追敌"
            if los_enemy:
                th = 0
                if d_enemy > 3.2 * S: th = 1
                elif d_enemy < 1.8 * S and self.behind_clear(mx, my, heading, 0.9 * S): th = -1
                move_act = face_enemy_act(th, desired)
            else:
                move_act, _wp = chase_act(ex, ey)
        elif weapon == "homing":
            # if my homing missile in flight, keep clear of its line
            mine_missile = None
            for p in (obs.get("projectiles") or []):
                if p.get("kind") == "homing" and p.get("owner") == my_id: mine_missile = p; break
            if mine_missile is not None:
                # flee far from the missile so the enemy stays nearest to it when it arms
                move_act = self.flee_from_point(mx, my, heading, float(mine_missile["x"]), float(mine_missile["y"]))
                thought_txt = "追踪弹"
            else:
                ix, iy, tt = self.intercept_point(mx, my, ex, ey, evx, evy, bullet_speed)
                desired = angle_to(mx, my, ix, iy)
                mate_block = any(abs(ang_diff(angle_to(mx, my, float(mt["x"]), float(mt["y"])), desired)) < 10.0 and math.hypot(float(mt["x"]) - mx, float(mt["y"]) - my) < d_enemy for mt in mates_raw)
                _hom_desp = (tick > 110 and abs(ang_diff(desired, heading)) <= 22.0 and d_enemy < 7.0 * S and
                             self.ray_wall(mx, my, *dir_vec(heading), 1.4 * S)[0] > 1.2 * S)
                if (los_enemy and abs(ang_diff(desired, heading)) <= 12.0 and 0.9 * S < d_enemy < 6.5 * S and not mate_block and not self.prev_fire) or (_hom_desp and not mate_block and not self.prev_fire):
                    fire = True; handled_fire_pulse = True; self.last_pulse = tick; self.last_shot = tick; self.flee_until = tick + 14
                    move_act = face_enemy_act(0, heading); thought_txt = "追踪弹"
                elif los_enemy:
                    th = 1 if d_enemy > 3.2 * S else (-1 if (d_enemy < 1.7 * S and self.behind_clear(mx, my, heading, 0.9 * S)) else 0)
                    move_act = face_enemy_act(th, desired); thought_txt = "追踪弹"
                else:
                    move_act, _wp = chase_act(ex, ey); thought_txt = "追敌"
        elif weapon == "remote":
            if mine_missile_rc(mine_missile=None, obs=obs, my_id=my_id):
                pass  # handled locked above normally
            ix, iy, tt = self.intercept_point(mx, my, ex, ey, evx, evy, bullet_speed)
            desired = angle_to(mx, my, ix, iy)
            mate_block = any(abs(ang_diff(angle_to(mx, my, float(mt["x"]), float(mt["y"])), desired)) < 10.0 and math.hypot(float(mt["x"]) - mx, float(mt["y"]) - my) < d_enemy for mt in mates_raw)
            if los_enemy and abs(ang_diff(desired, heading)) <= 7.0 and 0.9 * S < d_enemy < 4.8 * S and not mate_block and not self.prev_fire:
                fire = True; handled_fire_pulse = True; self.last_pulse = tick; self.last_shot = tick
                move_act = face_enemy_act(0, heading); thought_txt = "遥控弹"
            elif los_enemy:
                th = 1 if d_enemy > 3.0 * S else (-1 if (d_enemy < 1.6 * S and self.behind_clear(mx, my, heading, 0.9 * S)) else 0)
                move_act = face_enemy_act(th, desired); thought_txt = "遥控弹"
            else:
                move_act, _wp = chase_act(ex, ey); thought_txt = "追敌"
        elif weapon == "death_ray":
            if control_locked:
                move_act = {"forward": False, "backward": False, "left": False, "right": False}; thought_txt = "死光"
            else:
                # death ray pierces walls: aim at enemy position at charge-end (+15)
                px = ex + evx * 15.0; py = ey + evy * 15.0
                desired = angle_to(mx, my, px, py)
                # heading-ray alignment vs future enemy pos (beam angle = current heading)
                hdx, hdy = dir_vec(heading)
                proj_f = (px - mx) * hdx + (py - my) * hdy
                perp_f = abs(-(px - mx) * hdy + (py - my) * hdx)
                ux = (mx - ex) / d_enemy if d_enemy > 0 else 0.0; uy = (my - ey) / d_enemy if d_enemy > 0 else 0.0
                v_toward = evx * ux + evy * uy
                perp_v = abs(evx * uy - evy * ux) if d_enemy > 0 else 0.0
                esp = math.hypot(evx, evy)
                mate_block = False
                for mt in mates_raw:
                    mdx_ = float(mt["x"]) - mx; mdy_ = float(mt["y"]) - my
                    mproj = mdx_ * hdx + mdy_ * hdy; mperp = abs(-mdx_ * hdy + mdy_ * hdx)
                    if 0.2 * S < mproj < proj_f + 1.0 * S and mperp < 0.32 * S:
                        mate_block = True; break
                ok_aim = (perp_v < 0.058 * S) or (esp < 0.020 * S) or (v_toward > 0.020 * S)
                aligned = (0.8 * S < proj_f < 9.0 * S and perp_f < 0.26 * S)
                if aligned and d_enemy > 0.9 * S and ok_aim and not mate_block and not self.prev_fire:
                    fire = True; handled_fire_pulse = True; self.last_pulse = tick; self.last_shot = tick
                    if my_team is not None: self.queue_say(f"D{desired:.0f}")
                    move_act = face_enemy_act(0, heading); thought_txt = "死光"
                elif d_enemy < 6.0 * S:
                    th = 1 if (los_enemy and d_enemy > 3.4 * S) else (-1 if (los_enemy and d_enemy < 1.6 * S and self.behind_clear(mx, my, heading, 0.9 * S)) else 0)
                    move_act = face_enemy_act(th, desired); thought_txt = "死光瞄"
                else:
                    move_act, _wp = chase_act(ex, ey); thought_txt = "追敌"
        elif weapon == "mine":
            mines_left = int(me.get("mines_left") or 0)
            aim = angle_to(mx, my, ex, ey)
            # drop condition: enemy approaching along my facing
            dxh, dyh = dir_vec(heading)
            proj_e = (ex - mx) * dxh + (ey - my) * dyh
            perp_e = abs(-(ex - mx) * dyh + (ey - my) * dxh)
            v_toward_me = -(evx * dxh + evy * dyh)
            tw, _ax = self.ray_wall(mx, my, dxh, dyh, 2.0 * S)
            base_ok = (mines_left > 0 and tick - self.last_pulse >= 4 and not self.prev_fire and tw > 0.55 * S)
            near_own_mine = any(math.hypot(km["x"] - (mx + dxh * 0.7 * S), km["y"] - (my + dyh * 0.7 * S)) < 0.7 * S for km in self.known_mines if km.get("owner") == my_id)
            approach_drop = (1.1 * S < proj_e < 3.4 * S and perp_e < 0.45 * S and v_toward_me > 0.015 * S and
                             abs(ang_diff(aim, heading)) < 16.0 and los_enemy)
            # lay mines ahead along my travel/enemy direction to convert to bullet weapon sooner
            path_wp = self.waypoint_to(mx, my, ex, ey, frozenset(self.cell_of(km["x"], km["y"]) for km in self.known_mines))
            path_dir = angle_to(mx, my, path_wp[0], path_wp[1])
            path_drop = (d_enemy > 2.0 * S and abs(ang_diff(path_dir, heading)) < 40.0 and not near_own_mine)
            early_drop = (tick < 80 and abs(ang_diff(aim, heading)) < 55.0 and not near_own_mine and d_enemy > 1.2 * S)
            force_drop = (abs(ang_diff(aim, heading)) < 55.0 and not near_own_mine and d_enemy > 1.2 * S and
                          (mines_left == 1 or tick > 150))
            can_drop = base_ok and (approach_drop or path_drop or early_drop or force_drop)
            if can_drop:
                fire = True; handled_fire_pulse = True; self.last_pulse = tick; self.last_shot = tick
                self.flee_until = tick + 10
                self.flee_mode = "reverse" if approach_drop else "sidestep"
                sgn = 1.0 if (mines_left % 2 == 1) else -1.0
                self.flee_heading = ang_norm(heading + sgn * 85.0)
                move_act = face_enemy_act(0, heading); thought_txt = "布雷"
            elif tick < self.flee_until:
                if self.flee_mode == "sidestep":
                    move_act = self.steer(self.flee_heading, 1, heading); thought_txt = "布雷横移"
                else:
                    th = -1 if self.behind_clear(mx, my, heading, 0.9 * S) else 1
                    move_act = face_enemy_act(th, aim); thought_txt = "布雷后撤"
            elif los_enemy:
                th = 0
                if d_enemy < 1.9 * S and self.behind_clear(mx, my, heading, 0.9 * S): th = -1
                elif d_enemy > 3.0 * S: th = 1
                move_act = face_enemy_act(th, aim); thought_txt = "诱敌"
            else:
                move_act, _wp = chase_act(ex, ey); thought_txt = "追敌"
        elif weapon == "frag":
            # handled via my_frag above when in flight; here launch
            res = None
            if not self.prev_fire and tick - self.last_pulse >= 3 and live_bullets < 3:
                for variant in (heading, ang_norm(heading - 10.0), ang_norm(heading + 10.0)):
                    mdx, mdy = dir_vec(variant)
                    sx = mx + mdx * 0.28125 * S; sy = my + mdy * 0.28125 * S
                    ev = self.trace_eval(sx, sy, variant, bullet_speed, 100, target_tanks, ignore_first_leg_self=1)
                    legs = ev["legs"]
                    if ev["first"] is not None and ev["first"] == int(chosen.get("id")) and ev["kind"] == "body":
                        res = variant; break
                    # wall impact near enemy?
                    if legs:
                        fx_, fy_ = legs[0][2], legs[0][3]
                        ft = legs[0][5]
                        px = ex + evx * ft; py = ey + evy * ft
                        if math.hypot(fx_ - px, fy_ - py) < 0.60 * S and math.hypot(fx_ - mx, fy_ - my) > 1.5 * S:
                            res = variant; break
            ix, iy, tt = self.intercept_point(mx, my, ex, ey, evx, evy, bullet_speed)
            desired = angle_to(mx, my, ix, iy)
            if res is not None and d_enemy > 1.9 * S:
                fire = True; handled_fire_pulse = True; self.last_pulse = tick; self.last_shot = tick
                self.post_heading = ang_norm(res + 85.0); self.post_until = tick + 12
                move_act = self.steer(res, 0, heading); thought_txt = "破片弹"
            elif los_enemy:
                th = 1 if d_enemy > 3.4 * S else (-1 if (d_enemy < 1.9 * S and self.behind_clear(mx, my, heading, 0.9 * S)) else 0)
                move_act = face_enemy_act(th, desired); thought_txt = "破片弹"
            else:
                move_act, _wp = chase_act(ex, ey); thought_txt = "追敌"
        elif toro_ready:
            _toro_long = (self.toro_ready_since is not None and tick - self.toro_ready_since > 170)
            if (toro_trigger_ok() or (_toro_long and toro_trigger_ok(desperate=True))) and not self.prev_fire:
                fire = True; handled_fire_pulse = True; self.last_pulse = tick; self.last_shot = tick; thought_txt = "蛮牛冲锋"
                move_act = face_enemy_act(0, heading)
            else:
                aim = angle_to(mx, my, ex + evx * 10.0, ey + evy * 10.0)
                if los_enemy:
                    th = 0
                    if d_enemy > 2.3 * S: th = 1
                    elif d_enemy < 1.05 * S and self.behind_clear(mx, my, heading, 0.8 * S): th = -1
                    move_act = face_enemy_act(th, aim); thought_txt = "蛮牛待机"
                else:
                    move_act, _wp = chase_act(ex, ey); thought_txt = "追敌"
        elif weapon == "bullet":
            # shield aggression tweak: closer range
            shield_mine = (equip_kind == "shield")
            shot = None
            max_live = 3 if (shield_mine or (et and et.get("shield_impacts", 0) > 0)) else 2
            _cd_need = 4 if (et is not None and et.get("shield_impacts", 0) > 0) else 7
            cooldown_ok = (tick - self.last_shot >= _cd_need) or d_enemy < 1.3 * S
            if live_bullets < max_live and cooldown_ok and not self.prev_fire:
                shot = verified_bullet_shot()
            ix, iy, tt = self.intercept_point(mx, my, ex, ey, evx, evy, bullet_speed)
            direct_ang = angle_to(mx, my, ix, iy)
            desired = direct_ang
            def enemy_aim_jink():
                # enemy already lined up on me at close range and I have no shot: sidestep off their line
                _jink_max = 3.2 * S if tick <= self.warn_until else 2.1 * S
                if d_enemy < 1.0 * S or d_enemy > _jink_max: return None
                to_me = angle_to(ex, ey, mx, my)
                if abs(ang_diff(to_me, float(et["angle"]))) > 5.0: return None
                dx, dy = dir_vec(to_me)
                for (px, py) in ((-dy, dx), (dy, -dx)):
                    txp = mx + px * 1.0 * S; typ = my + py * 1.0 * S
                    if self.point_in_wall(txp, typ, 0.24 * S): continue
                    if any(math.hypot(km["x"] - txp, km["y"] - typ) < 0.5 * S for km in self.known_mines): continue
                    return self.move_toward_point(mx, my, heading, txp, typ, True)[0]
                return None
            if shot is not None:
                s_ang, s_ev = shot
                fire = True; handled_fire_pulse = True; self.last_shot = tick; self.last_pulse = tick
                # post-shot: sidestep off the shot line (returning bullet safety)
                for sgn_ in (85.0, -85.0):
                    cand_h = ang_norm(s_ang + sgn_)
                    cdx, cdy = dir_vec(cand_h)
                    if not self.point_in_wall(mx + cdx * 0.9 * S, my + cdy * 0.9 * S, 0.24 * S):
                        self.post_heading = cand_h; break
                else:
                    self.post_heading = ang_norm(s_ang + 85.0)
                self.post_until = tick + 13
                _ht = s_ev.get("time") if isinstance(s_ev, dict) else None
                self.hold_until = tick + int(clamp(min(_ht or 25, 18) + 3, 8, 21))
                # if firing variant needs a turn this tick, stay still for accuracy
                move_act = self.steer(s_ang, 0, heading); thought_txt = "开火"
            elif tick < self.hold_until and live_bullets > 0:
                # wait stationary for the shot to resolve (sim trace assumed a stationary shooter)
                move_act = {"forward": False, "backward": False, "left": False, "right": False}; thought_txt = "待弹落"
            elif los_enemy and enemy_aim_jink() is not None:
                move_act = enemy_aim_jink(); thought_txt = "闪避线"
            elif los_enemy:
                if et is not None and et.get("shield_impacts", 0) > 0:
                    # keep range to bounce shots off the shield safely (deplete its 2 impacts)
                    th = 1 if d_enemy > 3.1 * S else (-1 if (d_enemy < 2.1 * S and self.behind_clear(mx, my, heading, 0.9 * S)) else 0)
                elif shield_mine:
                    th = 1 if d_enemy > 2.3 * S else (-1 if (d_enemy < 1.35 * S and self.behind_clear(mx, my, heading, 0.9 * S)) else 0)
                else:
                    th = 1 if d_enemy > 2.8 * S else (-1 if (d_enemy < 1.55 * S and self.behind_clear(mx, my, heading, 0.9 * S)) else 0)
                if th == 0:
                    # stationary band: periodically strafe diagonally to avoid being a fixed target
                    if self.stationary_since is None: self.stationary_since = tick
                    strafe_now = False
                    if tick < self.strafe_until:
                        strafe_now = True
                    elif tick - self.stationary_since >= 11 and tick - self.last_strafe_end >= 13 and d_enemy < 3.4 * S:
                        self.strafe_sign = -self.strafe_sign
                        self.strafe_until = tick + 9; self.last_strafe_end = tick + 9
                        strafe_now = True
                    if strafe_now:
                        move_act = face_enemy_act(1, ang_norm(desired + self.strafe_sign * 72.0)); thought_txt = "横移"
                    else:
                        move_act = face_enemy_act(th, desired); thought_txt = "瞄准"
                else:
                    self.stationary_since = None
                    move_act = face_enemy_act(th, desired); thought_txt = "瞄准"
            else:
                # bank desired angle when close-ish and no LOS: mirror enemy future
                move_act, _wp = chase_act(ex, ey); thought_txt = "追敌"
                if d_enemy < 6.0 * S:
                    fpx = ex + evx * tt; fpy = ey + evy * tt
                    best_bank = None; best_bd = 1e9
                    for (x1, y1, x2, y2) in self.segs:
                        cand = None
                        if abs(x1 - x2) < 1e-6:
                            mrx = 2.0 * x1 - fpx; mry = fpy
                            if abs(mrx - mx) > 1e-6:
                                by = my + (mry - my) * (x1 - mx) / (mrx - mx)
                                if min(y1, y2) - 0.25 * S <= by <= max(y1, y2) + 0.25 * S:
                                    cand = angle_to(mx, my, mrx, mry)
                        elif abs(y1 - y2) < 1e-6:
                            mry = 2.0 * y1 - fpy; mrx = fpx
                            if abs(mry - my) > 1e-6:
                                bx = mx + (mrx - mx) * (y1 - my) / (mry - my)
                                if min(x1, x2) - 0.25 * S <= bx <= max(x1, x2) + 0.25 * S:
                                    cand = angle_to(mx, my, mrx, mry)
                        if cand is not None:
                            dd = abs(ang_diff(cand, heading))
                            if dd < best_bd: best_bd = dd; best_bank = cand
                    if best_bank is not None and abs(ang_diff(best_bank, heading)) < 9.0:
                        # try firing bank shot now (verified)
                        bshot = verified_bullet_shot()
                        if bshot is not None and cooldown_ok and live_bullets < max_live:
                            s_ang, s_ev = bshot
                            fire = True; handled_fire_pulse = True; self.last_shot = tick; self.last_pulse = tick
                            self.post_heading = ang_norm(s_ang + 85.0); self.post_until = tick + 13; self.hold_until = tick + 30
                            move_act = self.steer(s_ang, 0, heading); thought_txt = "借墙开火"
            thought_txt = thought_txt
        else:
            # unknown weapon: treat like bullet aiming without firing specials
            move_act, _wp = chase_act(ex, ey); thought_txt = "追敌"
        # ---------- crate seeking (only when not firing this tick and no special in hand) ----------
        if not fire and not handled_fire_pulse:
            crates = obs.get("crates") or []
            best_crate = None; best_cd = 1e18; best_valuable = False
            have_special = weapon != "bullet" or my_frag is not None
            _dmine = self.bfs_dist_field(self.cell_of(mx, my)) if crates else {}
            _denemy = self.bfs_dist_field(self.cell_of(ex, ey)) if crates else {}
            for cr in crates:
                try:
                    cx = float(cr["x"]); cy = float(cr["y"])
                except Exception: continue
                cw = cr.get("weapon"); ce = cr.get("equip")
                qualifies = False
                if cw and not have_special: qualifies = True
                if ce and equip_kind is None: qualifies = True
                if not qualifies: continue
                valuable = (cw in ("laser", "death_ray", "gatling", "frag")) or (ce in ("shield", "el_toro"))
                cc = self.cell_of(cx, cy)
                bm = _dmine.get(cc, 99); be = _denemy.get(cc, 99)
                if self.teammate_crate is not None and tick <= self.teammate_crate_until:
                    if math.hypot(cx - self.teammate_crate[0], cy - self.teammate_crate[1]) < 0.4 * S:
                        continue
                race_ok = (bm <= be + 1) if valuable else (bm < be)
                if race_ok or d_enemy > 3.2 * S:
                    if bm < best_cd: best_cd = bm; best_crate = cr; best_valuable = valuable
            if best_crate is not None and best_cd < 9 and d_enemy > 1.6 * S:
                cx = float(best_crate["x"]); cy = float(best_crate["y"])
                if self.crate_claimed != (round(cx), round(cy)):
                    self.crate_claimed = (round(cx), round(cy))
                    if my_team is not None: self.queue_say(f"C{cx:.0f},{cy:.0f}")
                # valuable crates are worth contesting even with LOS (unless enemy is right on top of us)
                if (best_valuable and d_enemy > 1.7 * S) or not los_enemy or d_enemy > 2.6 * S:
                    move_act, _wp = chase_act(cx, cy, allow_reverse=False); thought_txt = "抢道具"
        # ---------- stuck detection ----------
        self.stuck_hist.append((mx, my))
        if len(self.stuck_hist) > 22: self.stuck_hist.pop(0)
        if tick < self.unstuck_until:
            act = {"forward": False, "backward": True, "left": self.unstuck_sign < 0, "right": self.unstuck_sign > 0, "fire": fire and weapon == "gatling"}
            if weapon != "gatling": act["fire"] = False
            self.prev_fire = act["fire"]
            return act, "脱困", self.pop_say()
        if len(self.stuck_hist) >= 22:
            x0, y0 = self.stuck_hist[0]
            if math.hypot(mx - x0, my - y0) < 0.06 * S and move_act and (move_act.get("forward") or move_act.get("backward")):
                self.unstuck_until = tick + 10
                self.unstuck_sign = 1 if ((my_id + tick) % 2 == 0) else -1
                self.stuck_hist = []
                act = {"forward": False, "backward": True, "left": self.unstuck_sign < 0, "right": self.unstuck_sign > 0, "fire": False}
                self.prev_fire = False
                return act, "脱困", self.pop_say()
        # ---------- mine crossing guard ----------
        if move_act is not None and (move_act.get("forward") or move_act.get("backward")) and self.known_mines:
            try:
                hdx, hdy = dir_vec(heading)
                sgn = 1.0 if move_act.get("forward") else -1.0
                for km in self.known_mines:
                    rx = km["x"] - mx; ry = km["y"] - my
                    proj = (rx * hdx + ry * hdy) * sgn
                    perp = abs(-rx * hdy + ry * hdx)
                    if 0.05 * S < proj < 0.80 * S and perp < 0.34 * S:
                        side = 1.0 if (-rx * hdy + ry * hdx) >= 0 else -1.0
                        move_act = self.steer(ang_norm(heading - side * 85.0 * sgn), 1, heading)
                        break
            except Exception:
                pass
        # ---------- armed homing flee (maximise BFS distance from the missile) ----------
        if homing_threat is not None:
            _hd = math.hypot(float(homing_threat["x"]) - mx, float(homing_threat["y"]) - my)
            if _hd > 1.1 * S:
                fact = self.flee_from_point(mx, my, heading, float(homing_threat["x"]), float(homing_threat["y"]))
                self.prev_fire = False
                return {"forward": bool(fact.get("forward")), "backward": bool(fact.get("backward")),
                        "left": bool(fact.get("left")), "right": bool(fact.get("right")), "fire": False}, "逃导弹", self.pop_say()
        # ---------- danger override ----------
        if (danger or mine_danger) and move_act is not None:
            goal = (ex, ey)
            dact = self.dodge_action(obs, me, heading, points, static_segs, goal, bullet_segs)
            # preserve gatling spray while dodging if roughly aiming
            keep_fire = fire
            act = {"forward": dact.get("forward", False), "backward": dact.get("backward", False),
                   "left": dact.get("left", False), "right": dact.get("right", False),
                   "fire": keep_fire if weapon == "gatling" else False}
            if weapon != "bullet" and handled_fire_pulse and not danger:
                act["fire"] = fire
            self.prev_fire = act["fire"]
            th = "避弹"
            return act, th, self.pop_say()
        if move_act is None:
            move_act = {"forward": False, "backward": False, "left": False, "right": False}
        act = {"forward": bool(move_act.get("forward")), "backward": bool(move_act.get("backward")),
               "left": bool(move_act.get("left")), "right": bool(move_act.get("right")),
               "fire": bool(fire)}
        # latch safety: pulses require previous tick fire False (handlers check prev_fire mostly);
        # bullet/gatling: gatling may hold; others if prev_fire and fire set -> force False this tick
        if act["fire"] and self.prev_fire and weapon != "gatling":
            act["fire"] = False
        self.prev_fire = act["fire"]
        # thought throttling handled in main formatting via returning text
        return act, thought_txt, self.pop_say()

def mine_missile_rc(mine_missile, obs, my_id):
    return False

def main():
    bot = Bot()
    out = sys.stdout
    last_thought_tick = -99; last_thought_text = None
    for line in sys.stdin:
        if not line.strip(): continue
        try:
            obs = json.loads(line)
        except Exception:
            continue
        if obs.get("type") == "end":
            break
        rnd = obs.get("round"); tick = obs.get("tick")
        try:
            act, thought, say = bot.decide(obs)
        except Exception:
            act = {"forward": False, "backward": False, "left": False, "right": False, "fire": False}
            thought = None; say = None; bot.prev_fire = False
        msg = {"round": rnd, "tick": tick,
               "forward": bool(act.get("forward")), "backward": bool(act.get("backward")),
               "left": bool(act.get("left")), "right": bool(act.get("right")), "fire": bool(act.get("fire"))}
        if say: msg["say"] = str(say)[:64]
        tnum = tick if isinstance(tick, int) else 0
        if thought is not None:
            ts = str(thought)[:8]
            if ts != last_thought_text or tnum - last_thought_tick >= 55:
                if ts != last_thought_text and tnum - last_thought_tick < 5:
                    pass  # 5-tick limit: skip this update (keep old displayed)
                else:
                    msg["thought"] = ts; last_thought_text = ts; last_thought_tick = tnum
        try:
            out.write(json.dumps(msg, ensure_ascii=False) + "\n"); out.flush()
        except Exception:
            break

if __name__ == "__main__":
    main()
