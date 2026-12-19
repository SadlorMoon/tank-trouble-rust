#!/usr/bin/env python3
"""EmberBot: pure-stdlib Tank Trouble bot (no wasmtime, no external deps).

Strategy: BFS maze navigation, wall-reflection bullet tracing, lead aiming,
per-tick threat dodging (bullets/projectiles/lasers/death rays/mines/toro),
weapon-specific fire control for all 9 specials, crate racing, and simple
team coordination (focus claims + human-readable say warnings).
"""
import json, math, sys
from collections import deque

EPS = 1e-9

def norm180(a):
    a = (a + 180.0) % 360.0 - 180.0
    return a

def ang_of(dx, dy):
    return math.degrees(math.atan2(dx, -dy)) % 360.0

def dir_of(angle_deg):
    r = math.radians(angle_deg)
    return (math.sin(r), -math.cos(r))

def dist2(ax, ay, bx, by):
    dx = ax - bx; dy = ay - by
    return dx * dx + dy * dy

def clamp(v, lo, hi):
    return lo if v < lo else hi if v > hi else v

# ---------------------------------------------------------------- maze ----
class Maze:
    __slots__ = ("W", "H", "S", "T", "half", "unit", "walls", "rects",
                 "hblock", "vblock", "ow", "oh", "buckets")
    def __init__(self, m):
        self.W = int(m.get("width", 0) or 0)
        self.H = int(m.get("height", 0) or 0)
        self.S = float(m.get("scale", 0) or 0)
        self.T = float(m.get("wall_thickness", 0) or 0)
        self.half = self.T * 0.5
        self.unit = self.S / 50.0 if self.S else 1.0
        self.ow = self.W * self.S
        self.oh = self.H * self.S
        self.walls = []
        self.rects = []          # thick AABBs (x1,y1,x2,y2)
        self.hblock = [[False] * max(self.W, 0) for _ in range(self.H + 1)]
        self.vblock = [[False] * max(self.H, 0) for _ in range(self.W + 1)]
        for w in (m.get("walls") or []):
            try:
                x1, y1, x2, y2 = float(w[0]), float(w[1]), float(w[2]), float(w[3])
            except Exception:
                continue
            self.walls.append((x1, y1, x2, y2))
            h = self.half
            self.rects.append((min(x1, x2) - h, min(y1, y2) - h,
                                max(x1, x2) + h, max(y1, y2) + h))
            if self.S > 0 and self.W > 0:
                if abs(y1 - y2) < 1e-6:  # horizontal grid line
                    r = int(round(y1 / self.S)); c1 = int(round(min(x1, x2) / self.S)); c2 = int(round(max(x1, x2) / self.S))
                    for c in range(max(0, c1), min(self.W, c2)):
                        if 0 <= r <= self.H: self.hblock[r][c] = True
                elif abs(x1 - x2) < 1e-6:
                    c = int(round(x1 / self.S)); r1 = int(round(min(y1, y2) / self.S)); r2 = int(round(max(y1, y2) / self.S))
                    for r in range(max(0, r1), min(self.H, r2)):
                        if 0 <= c <= self.W: self.vblock[c][r] = True
        # outer frame always blocked
        for c in range(self.W):
            if self.H >= 0:
                self.hblock[0][c] = True; self.hblock[self.H][c] = True
        for r in range(self.H):
            self.vblock[0][r] = True; self.vblock[self.W][r] = True
        # spatial buckets (rects expanded by 0.32S) for fast clearance checks
        self.buckets = {}
        if self.S > 0:
            exp = 0.32 * self.S
            for rc in self.rects:
                cx1 = int(max(0, (rc[0] - exp) // self.S)); cx2 = int(min(self.W - 1, (rc[2] + exp) // self.S))
                cy1 = int(max(0, (rc[1] - exp) // self.S)); cy2 = int(min(self.H - 1, (rc[3] + exp) // self.S))
                for cx in range(cx1, cx2 + 1):
                    for cy in range(cy1, cy2 + 1):
                        self.buckets.setdefault((cx, cy), []).append(rc)

    def cell(self, x, y):
        if self.S <= 0: return (0, 0)
        cx = int(x // self.S); cy = int(y // self.S)
        return (clamp(cx, 0, self.W - 1), clamp(cy, 0, self.H - 1))

    def center(self, cell):
        return ((cell[0] + 0.5) * self.S, (cell[1] + 0.5) * self.S)

    def bfs(self, start, extra_blocked=None):
        """dist dict cell->steps from start cell; extra_blocked set of cells to skip."""
        W, H = self.W, self.H
        blocked = extra_blocked or ()
        d = {start: 0}
        q = deque([start])
        hb, vb = self.hblock, self.vblock
        while q:
            cx, cy = q.popleft()
            nd = d[(cx, cy)] + 1
            if cy > 0 and not hb[cy][cx] and (cx, cy - 1) not in d and (cx, cy - 1) not in blocked:
                d[(cx, cy - 1)] = nd; q.append((cx, cy - 1))
            if cy < H - 1 and not hb[cy + 1][cx] and (cx, cy + 1) not in d and (cx, cy + 1) not in blocked:
                d[(cx, cy + 1)] = nd; q.append((cx, cy + 1))
            if cx > 0 and not vb[cx][cy] and (cx - 1, cy) not in d and (cx - 1, cy) not in blocked:
                d[(cx - 1, cy)] = nd; q.append((cx - 1, cy))
            if cx < W - 1 and not vb[cx + 1][cy] and (cx + 1, cy) not in d and (cx + 1, cy) not in blocked:
                d[(cx + 1, cy)] = nd; q.append((cx + 1, cy))
        return d

    def bfs_next(self, start, goal, blocked=None):
        """Next cell after start on a shortest path to goal, or None."""
        if start == goal: return None
        # BFS from goal
        d = self.bfs(goal, extra_blocked=(blocked - {goal, start}) if blocked else None)
        if blocked and start not in d:
            return None
        if start not in d: return None
        cx, cy = start
        best = None; bestd = 1 << 30
        cand = []
        if cy > 0 and not self.hblock[cy][cx]: cand.append((cx, cy - 1))
        if cy < self.H - 1 and not self.hblock[cy + 1][cx]: cand.append((cx, cy + 1))
        if cx > 0 and not self.vblock[cx][cy]: cand.append((cx - 1, cy))
        if cx < self.W - 1 and not self.vblock[cx + 1][cy]: cand.append((cx + 1, cy))
        for c in cand:
            if d.get(c, 1 << 30) < bestd:
                bestd = d.get(c, 1 << 30); best = c
        return best

    def ray_first(self, x, y, dx, dy):
        """Nearest thick-wall hit along unit-ish ray (dx,dy not necessarily unit).
        Returns (t_along, nx, ny) t measured in units of the (dx,dy) vector length, or None."""
        best = None; bestt = float("inf"); bnx = bny = 0.0
        for (x1, y1, x2, y2) in self.rects:
            # slab test
            tmin = 0.0; tmax = float("inf"); nx = ny = 0.0; ok = True
            if abs(dx) < 1e-12:
                if x < x1 or x > x2: continue
            else:
                ta = (x1 - x) / dx; tb = (x2 - x) / dx
                if ta > tb: ta, tb = tb, ta
                if ta > tmin: tmin = ta; nx = -1.0 if dx > 0 else 1.0; ny = 0.0
                if tb < tmax: tmax = tb
                if tmin > tmax: continue
            if abs(dy) < 1e-12:
                if y < y1 or y > y2: continue
            else:
                ta = (y1 - y) / dy; tb = (y2 - y) / dy
                if ta > tb: ta, tb = tb, ta
                if ta > tmin: tmin = ta; nx = 0.0; ny = -1.0 if dy > 0 else 1.0
                if tb < tmax: tmax = tb
                if tmin > tmax: continue
            if tmin <= 1e-7: continue
            if tmin < bestt:
                bestt = tmin; bnx, bny = nx, ny
        if bestt == float("inf"):
            return None
        return (bestt, bnx, bny)

    def los(self, x1, y1, x2, y2, slack=0.0):
        dx = x2 - x1; dy = y2 - y1
        L = math.hypot(dx, dy)
        if L < 1e-9: return True
        hit = self.ray_first(x1, y1, dx / L, dy / L)
        if hit is None: return True
        return hit[0] >= L - slack

    def point_wall_clear(self, x, y, margin):
        """True if point at least `margin` from every wall rect (bucketed; margin<=0.32S assumed)."""
        m = margin
        rects = self.buckets.get(self.cell(x, y), ()) if getattr(self, "buckets", None) else self.rects
        # buckets were built with 0.32S expansion; if margin larger, fall back to all rects
        if m > 0.32 * self.S:
            rects = self.rects
        for (x1, y1, x2, y2) in rects:
            px = x1 if x < x1 else x2 if x > x2 else x
            py = y1 if y < y1 else y2 if y > y2 else y
            if (x - px) ** 2 + (y - py) ** 2 < m * m:
                return False
        return True

    def trace_legs(self, x, y, vx, vy, max_dist):
        """Reflecting path legs [(x1,y1,x2,y2)] up to max_dist total length."""
        legs = []
        cx, cy = x, y
        sp = math.hypot(vx, vy)
        if sp < 1e-12 or max_dist <= 0: return legs
        dx, dy = vx / sp, vy / sp
        traveled = 0.0
        guard = 0
        while traveled < max_dist and guard < 40:
            guard += 1
            rem = max_dist - traveled
            hit = self.ray_first(cx, cy, dx, dy)
            if hit is None or hit[0] >= rem:
                legs.append((cx, cy, cx + dx * rem, cy + dy * rem))
                break
            t, nx, ny = hit
            hx, hy = cx + dx * t, cy + dy * t
            legs.append((cx, cy, hx, hy))
            traveled += t
            cx, cy = hx + dx * 1e-4, hy + dy * 1e-4
            # reflect
            dot = dx * nx + dy * ny
            if abs(dot) < 1e-12:
                break
            dx, dy = dx - 2 * dot * nx, dy - 2 * dot * ny
            # nudge off the wall face a touch more
            cx += dx * 1e-3; cy += dy * 1e-3
        return legs

# ------------------------------------------------------------ equipment ----
def equip_kind(tank):
    if not tank: return None
    eq = tank.get("equipment")
    return parse_equip(eq)

def parse_equip(eq):
    if eq is None: return None
    if isinstance(eq, str): return eq
    if isinstance(eq, dict):
        for k in ("kind", "type", "name", "weapon", "equip"):
            v = eq.get(k)
            if isinstance(v, str) and v: return v
        # nested single key
        for k, v in eq.items():
            if isinstance(v, dict) and isinstance(k, str): return k
    return None

def equip_impacts(tank):
    if not tank: return None
    eq = tank.get("equipment")
    if isinstance(eq, dict):
        for k in ("impacts_left", "impact_left", "left", "charges", "count"):
            if k in eq: return eq[k]
    return None

def tank_team(t):
    if not t: return None
    return t.get("team")

# ------------------------------------------------------------------ bot ----
class Bot:
    def __init__(self):
        self.mazes = {}
        self.last_round = None
        self.last_tick = -1
        self.prev_pos = {}      # id -> (x,y,tick,round)
        self.vel = {}           # id -> (vx,vy) world/tick smoothed
        self.prev_fire = False
        self.target_id = None
        self.claims = {}        # sender id -> (target id, tick)
        self.last_target_say = -10 ** 9
        self.target_said = None
        self.last_say_tick = -10 ** 9
        self.warn_cooldown = {}
        self.mines_known = []   # (x,y,owner,add_tick,round)
        self.toro_start = {}    # owner -> tick
        self.hist = []          # own recent positions (tick,x,y)
        self.stuck_until = -1
        self.stuck_phase = 0
        self.stuck_point = None
        self.move_intent = False
        self.crank = 0
        self.thought_label = None
        self.thought_since = -10 ** 9
        self.no_fwd_until = -1  # suppress forward after own projectile spawn (turret-tip chase suicide)

    # -- maze cache
    def get_maze(self, m):
        walls = m.get("walls") or []
        key = (m.get("width"), m.get("height"), len(walls),
               hash(tuple(tuple(w) for w in walls)) if walls else 0)
        mz = self.mazes.get(key)
        if mz is None:
            if len(self.mazes) > 6: self.mazes.clear()
            mz = Maze(m)
            self.mazes[key] = mz
        return mz

    def reset_round(self, rnd):
        if self.last_round is not None and rnd != self.last_round:
            self.prev_pos.clear(); self.vel.clear(); self.claims.clear()
            self.mines_known = []; self.toro_start.clear(); self.hist = []
            self.target_id = None; self.stuck_until = -1; self.prev_fire = False
            self.target_said = None; self.thought_label = None; self.no_fwd_until = -1
        self.last_round = rnd

    # -- velocity tracking
    def track(self, tanks, tick, rnd):
        for t in tanks:
            tid = t.get("id")
            x, y = float(t.get("x", 0)), float(t.get("y", 0))
            prev = self.prev_pos.get(tid)
            if prev is not None and prev[3] == rnd and prev[2] < tick and tick - prev[2] <= 3:
                dt = tick - prev[2]
                vx = (x - prev[0]) / dt; vy = (y - prev[1]) / dt
                ovx, ovy = self.vel.get(tid, (0.0, 0.0))
                nvx = 0.55 * vx + 0.45 * ovx; nvy = 0.55 * vy + 0.45 * ovy
                # cap to plausible tank speed (units unknown here; cap later vs S)
                self.vel[tid] = (nvx, nvy)
            elif prev is not None and prev[3] != rnd:
                self.vel[tid] = (0.0, 0.0)
            self.prev_pos[tid] = (x, y, tick, rnd)

    def predict(self, mz, t, ticks, cap_ticks=45):
        x, y = float(t["x"]), float(t["y"])
        vx, vy = self.vel.get(t.get("id"), (0.0, 0.0))
        # cap speed to 4.2 units/tick
        sp = math.hypot(vx, vy); maxsp = 4.2 * mz.unit
        if sp > maxsp and sp > 0:
            vx *= maxsp / sp; vy *= maxsp / sp; sp = maxsp
        tt = min(float(ticks), float(cap_ticks))
        if sp < 1e-9 or tt <= 0: return (x, y)
        # stop extrapolation at wall (shrunk by tank radius)
        dx, dy = vx / sp, vy / sp
        hit = mz.ray_first(x, y, dx, dy)
        travel = sp * tt
        marg = 0.22 * mz.S
        if hit is not None:
            travel = min(travel, max(0.0, hit[0] - marg))
        return (x + dx * travel, y + dy * travel)

    # -- tank hit test: point in oriented hull/turret rects
    def point_hits_tank(self, px, py, tank, S, pad=0.0):
        cx, cy = float(tank["x"]), float(tank["y"])
        ang = float(tank.get("angle", 0))
        dx, dy = dir_of(ang)
        lx = px - cx; ly = py - cy
        along = lx * dx + ly * dy
        side = lx * (-dy) + ly * dx
        # hull: along [-0.223,0.223]S halfwidth 0.168S ; turret fwd extension to 0.30S hw 0.09S
        if -0.223 * S - pad <= along <= 0.223 * S + pad and abs(side) <= 0.168 * S + pad:
            return True
        if 0.223 * S - pad <= along <= 0.303 * S + pad and abs(side) <= 0.09 * S + pad:
            # turret back part also covers -0.124..0.223 with hw .124: hull already wider
            return True
        return False

    def seg_point_dist(self, px, py, ax, ay, bx, by):
        vx, vy = bx - ax, by - ay
        L2 = vx * vx + vy * vy
        if L2 < 1e-12: return math.hypot(px - ax, py - ay)
        t = clamp(((px - ax) * vx + (py - ay) * vy) / L2, 0.0, 1.0)
        return math.hypot(px - (ax + t * vx), py - (ay + t * vy))

    # ------------------------------------------------------------ steering
    def steer(self, me, desired_angle, move=True, urgent=False, allow_reverse=True):
        """Returns (f,b,l,r). Turn toward desired angle; move fwd (or rev if desired is behind)."""
        ang = float(me.get("angle", 0))
        diff = norm180(desired_angle - ang)
        f = b = l = r = False
        if abs(diff) > 5.0:
            if diff > 0: r = True
            else: l = True
        if move:
            fwd_lim = 85.0 if urgent else 55.0
            if abs(diff) <= fwd_lim:
                f = True
            elif allow_reverse and abs(diff) >= (95.0 if urgent else 125.0):
                b = True
                # when reversing, turning keys should head toward desired+180
                diff_rev = norm180(desired_angle + 180.0 - ang)
                l = r = False
                if abs(diff_rev) > 5.0:
                    if diff_rev > 0: r = True
                    else: l = True
            elif not urgent:
                move = False
            else:
                # urgent & sideways: creep forward while turning
                f = True
        return f, b, l, r, diff

    def steer_to_point(self, me, tx, ty, urgent=False, reach=0.18, S=None, allow_reverse=None):
        dx = tx - float(me["x"]); dy = ty - float(me["y"])
        d = math.hypot(dx, dy)
        if d < (reach * (S or 1)):
            return False, False, False, False, 0.0, d
        da = ang_of(dx, dy)
        if allow_reverse is None:
            allow_reverse = urgent
        f, b, l, r, diff = self.steer(me, da, move=True, urgent=urgent, allow_reverse=allow_reverse)
        return f, b, l, r, diff, d

    def nav_toward(self, mz, me, tx, ty, urgent=False):
        """BFS waypoint steering toward a point. Returns keys tuple."""
        S = mz.S
        mc = mz.cell(float(me["x"]), float(me["y"]))
        tc = mz.cell(tx, ty)
        # cells containing remembered mines are avoided (both own and enemy laid)
        mine_cells = None
        if self.mines_known:
            mine_cells = {mz.cell(m[0], m[1]) for m in self.mines_known}
            mine_cells.discard(mc); mine_cells.discard(tc)
            if not mine_cells: mine_cells = None
        if mc == tc:
            # same cell: go straight if line clear-ish, else via center
            if mz.los(float(me["x"]), float(me["y"]), tx, ty, slack=0.10 * S):
                return self.steer_to_point(me, tx, ty, urgent=urgent, reach=0.12, S=S)[:5]
            wc = mz.center(mc)
            if math.hypot(tx - wc[0], ty - wc[1]) > 0.2 * S:
                # head to center first if we're hugging a wall
                if math.hypot(float(me["x"]) - wc[0], float(me["y"]) - wc[1]) > 0.32 * S:
                    return self.steer_to_point(me, wc[0], wc[1], urgent=urgent, reach=0.16, S=S)[:5]
            return self.steer_to_point(me, tx, ty, urgent=urgent, reach=0.12, S=S)[:5]
        nxt = mz.bfs_next(mc, tc, blocked=mine_cells)
        if nxt is None and mine_cells:
            nxt = mz.bfs_next(mc, tc)
        if nxt is None:
            # target cell unreachable in cell graph: head to reachable cell closest to target
            reach = mz.bfs(mc)
            if reach:
                tcx, tcy = tc
                bestc = min(reach.keys(), key=lambda c: (c[0] - tcx) ** 2 + (c[1] - tcy) ** 2)
                if bestc != mc:
                    wx, wy = mz.center(bestc)
                    nxt2 = mz.bfs_next(mc, bestc)
                    if nxt2 is not None:
                        wx, wy = mz.center(nxt2)
                    return self.steer_to_point(me, wx, wy, urgent=urgent, reach=0.16, S=S)[:5]
                wx, wy = mz.center(mc)
                return self.steer_to_point(me, wx, wy, urgent=urgent, reach=0.16, S=S)[:5]
            return self.steer_to_point(me, tx, ty, urgent=urgent, reach=0.12, S=S)[:5]
        wx, wy = mz.center(nxt)
        # if final target visible from next-cell center area, aim at target once in next cell
        reach = 0.20
        return self.steer_to_point(me, wx, wy, urgent=urgent, reach=reach, S=S)[:5]

    # ------------------------------------------------------------ threats
    def bullet_threat_time(self, mz, me, bx, by, vx, vy, horizon_ticks, S):
        """Ticks until this bullet (reflecting) sample point enters my rect if I stay.
        Returns (t_hit or None, legs). Samples at each tick end."""
        sp = math.hypot(vx, vy)
        if sp < 1e-9: return None, []
        max_dist = sp * horizon_ticks
        legs = mz.trace_legs(bx, by, vx, vy, max_dist)
        # cumulative lengths
        cum = 0.0
        # build per-tick sample points from legs
        samples = []
        for (x1, y1, x2, y2) in legs:
            seglen = math.hypot(x2 - x1, y2 - y1)
            samples.append((x1, y1, x2, y2, cum, seglen))
            cum += seglen
        tick = 1
        total_ticks = int(horizon_ticks)
        pad = 0.015 * S
        for tick in range(1, total_ticks + 1):
            dneed = sp * tick
            # locate in legs
            px = py = None
            acc = 0.0
            for (x1, y1, x2, y2, cum0, seglen) in samples:
                if dneed <= cum0 + seglen + 1e-9:
                    tt = 0.0 if seglen < 1e-12 else (dneed - cum0) / seglen
                    px = x1 + (x2 - x1) * tt; py = y1 + (y2 - y1) * tt
                    break
                acc = cum0 + seglen
            if px is None: break
            if self.point_hits_tank(px, py, me, S, pad=pad):
                return tick, legs
        return None, legs

    def choose_dodge(self, mz, me, avoid_point, threat_dir, S, tick):
        """Pick a nearby point away from threat; returns (x,y)."""
        mx, my = float(me["x"]), float(me["y"])
        best = None; bestscore = -1e18
        # candidate directions: perpendicular-ish first via scoring
        for k in range(16):
            a = math.radians(k * 22.5)
            for dd in (0.55, 0.95, 1.35):
                cx = mx + math.cos(a) * dd * S
                cy = my + math.sin(a) * dd * S
                if cx < 0.24 * S or cy < 0.24 * S or cx > mz.ow - 0.24 * S or cy > mz.oh - 0.24 * S:
                    continue
                if not mz.point_wall_clear(cx, cy, 0.20 * S):
                    continue
                # distance from avoid point (threat position/path point)
                d_avoid = math.hypot(cx - avoid_point[0], cy - avoid_point[1])
                # perpendicular preference vs threat dir (unit)
                mvx, mvy = math.cos(a), math.sin(a)
                perp = 1.0 - abs(mvx * threat_dir[0] + mvy * threat_dir[1])
                # wall clearance bonus: cell openness
                score = d_avoid * 1.4 + perp * 0.8 * S - dd * 0.55 * S
                # avoid known mine cells
                for (mnx, mny, *_rest) in [(m[0], m[1]) for m in self.mines_known]:
                    if math.hypot(cx - mnx, cy - mny) < 0.55 * S:
                        score -= 3.0 * S
                # prefer points whose cell is not on threat's line: distance to threat origin ray handled by avoid dist
                if score > bestscore:
                    bestscore = score; best = (cx, cy)
        if best is None:
            # fallback: reverse away from avoid point
            dx = mx - avoid_point[0]; dy = my - avoid_point[1]
            L = math.hypot(dx, dy) or 1.0
            return (clamp(mx + dx / L * S, 0.2 * S, mz.ow - 0.2 * S),
                    clamp(my + dy / L * S, 0.2 * S, mz.oh - 0.2 * S))
        return best

    # ------------------------------------------------------------ tracing shots
    def trace_first_victim(self, mz, me, angle_deg, tanks_by_id, S, max_ticks=90, target_id=None):
        """Simulate a normal bullet fired at angle_deg. Tanks assumed moving at tracked
        velocity (capped prediction). Returns (victim_id or None, hit_tick, legs).
        Shielded tanks block normal bullets (treated as non-victims that stop the shot
        if their shield circle is entered before a victim)."""
        dx, dy = dir_of(angle_deg)
        mx = float(me["x"]) + dx * 0.28125 * S
        my = float(me["y"]) + dy * 0.28125 * S
        sp = 0.09 * S  # per tick
        legs = mz.trace_legs(mx, my, dx * sp, dy * sp, sp * max_ticks)
        # per tick sampling
        # precompute predicted positions per tick for relevant tanks
        ids = list(tanks_by_id.keys())
        pred = {}
        traj = {}  # tid -> (x,y,vx,vy,freeze_tick) with velocity frozen at wall (one raycast each)
        for tid in ids:
            t = tanks_by_id[tid]
            if not t.get("alive", True): continue
            pred[tid] = t
            vx, vy = self.vel.get(tid, (0.0, 0.0))
            spv = math.hypot(vx, vy); maxsp = 4.2 * mz.unit
            if spv > maxsp and spv > 0:
                vx *= maxsp / spv; vy *= maxsp / spv; spv = maxsp
            freeze = 40
            if spv > 1e-9:
                dxv, dyv = vx / spv, vy / spv
                hit = mz.ray_first(float(t["x"]), float(t["y"]), dxv, dyv)
                if hit is not None:
                    freeze = int(max(0, (hit[0] - 0.22 * S) / spv))
                freeze = min(freeze, 40)
            traj[tid] = (float(t["x"]), float(t["y"]), vx, vy, freeze)

            def _pred_pos(tid_, tick_, traj=traj):
                x0, y0, vx_, vy_, fr = traj[tid_]
                tt = min(tick_, fr)
                return (x0 + vx_ * tt, y0 + vy_ * tt)
        # cumulative leg offsets
        leginfo = []
        cum = 0.0
        for (x1, y1, x2, y2) in legs:
            seglen = math.hypot(x2 - x1, y2 - y1)
            leginfo.append((x1, y1, x2, y2, cum, seglen)); cum += seglen
        for tick in range(2, max_ticks + 1):  # tick1 = first movement; spawn tick is 0
            dneed = sp * (tick - 1)
            px = py = None
            for (x1, y1, x2, y2, cum0, seglen) in leginfo:
                if dneed <= cum0 + seglen + 1e-9:
                    tt = 0.0 if seglen < 1e-12 else (dneed - cum0) / seglen
                    px = x1 + (x2 - x1) * tt; py = y1 + (y2 - y1) * tt
                    break
            if px is None: break
            # shield circles first (non-me shielded tanks): bullet bounces, shot wasted wrt them
            for tid, t in pred.items():
                if tid == me.get("id"): continue
                if equip_kind(t) == "shield":
                    imp = equip_impacts(t)
                    if imp is None or imp > 0:
                        if math.hypot(px - float(t["x"]), py - float(t["y"])) < 0.70 * S:
                            # only blocks if it is before any victim this tick (approx: treat as blocker)
                            return ("shield", tick, legs)
            for tid, t in pred.items():
                if tid == me.get("id"):
                    # my own rect (static; we suppress forward for 2 ticks after spawning):
                    # tick2 = first movement sample; a bounce within that tick cancels shooter
                    # immunity, so self-hits from tick2 onward are real. Later returns also count.
                    if self.point_hits_tank(px, py, t, S, pad=0.0):
                        return (tid, tick, legs)
                    continue
                # predicted enemy pos at this tick
                gx, gy = _pred_pos(tid, tick)
                fake = dict(t); fake["x"] = gx; fake["y"] = gy
                if self.point_hits_tank(px, py, fake, S, pad=0.03 * S):
                    return (tid, tick, legs)
        return (None, None, legs)

    def laser_first_victim(self, mz, me, angle_deg, tanks_by_id, S):
        """Trace laser ray (reflecting) up to 11.2S. Return first victim id (not counting
        shooter within first 0.15S) using predicted positions by path-time."""
        dx, dy = dir_of(angle_deg)
        mx = float(me["x"]) + dx * 0.28125 * S
        my = float(me["y"]) + dy * 0.28125 * S
        max_len = 11.2 * S
        legs = mz.trace_legs(mx, my, dx, dy, max_len)
        best = None; bestd = float("inf")
        ladist = 0.0
        for (x1, y1, x2, y2) in legs:
            seglen = math.hypot(x2 - x1, y2 - y1)
            ux, uy = ((x2 - x1) / seglen, (y2 - y1) / seglen) if seglen > 1e-9 else (0, 0)
            for tid, t in tanks_by_id.items():
                if not t.get("alive", True): continue
                # approximate arrival tick along path: path_dist / (1.4S per tick)
                # project center onto this leg
                for frac in (0.0,):
                    pass
                # closest point param on leg to tank center (current pos; movement small)
                vx, vy = x2 - x1, y2 - y1
                L2 = vx * vx + vy * vy
                if L2 < 1e-12: continue
                tt = clamp(((float(t["x"]) - x1) * vx + (float(t["y"]) - y1) * vy) / L2, 0.0, 1.0)
                dper = math.hypot(float(t["x"]) - (x1 + tt * vx), float(t["y"]) - (y1 + tt * vy))
                dalong = ladist + tt * seglen
                tick_arr = dalong / (1.4 * S)
                gx, gy = self.predict(mz, t, tick_arr, cap_ticks=12)
                fake = dict(t); fake["x"] = gx; fake["y"] = gy
                # distance from predicted center to leg line point at arrival: recompute perp dist to leg segment
                dper2 = self.seg_point_dist(gx, gy, x1, y1, x2, y2)
                hitr = 0.20 * S
                if tid == me.get("id"):
                    if dalong < 0.15 * S: continue
                    if dper2 < hitr and dalong < bestd:
                        bestd = dalong; best = tid
                else:
                    if dper2 < hitr and dalong < bestd:
                        bestd = dalong; best = tid
            ladist += seglen
        return best, legs

    # ------------------------------------------------------------ main decision
    def decide(self, obs):
        tick = int(obs.get("tick", 0) or 0)
        rnd = obs.get("round", 1)
        self.reset_round(rnd)
        me = obs.get("me") or {}
        tanks = obs.get("tanks") or []
        maze_raw = obs.get("maze") or {}
        mz = self.get_maze(maze_raw)
        S = mz.S if mz.S > 0 else 62.0
        unit = S / 50.0
        my_id = obs.get("my_id", me.get("id", 0))
        my_team = me.get("team")
        if my_team is None:
            for t in tanks:
                if t.get("id") == my_id and t.get("team") is not None:
                    my_team = t.get("team"); break
        by_id = {}
        for t in tanks:
            by_id[t.get("id")] = t
        if me.get("id") is not None and my_id not in by_id:
            by_id[my_id] = me
        # me missing fields => fall back to tanks entry
        if "x" not in me and my_id in by_id:
            me = by_id[my_id]
        self.track(tanks, tick, rnd)

        # events processing (mines, toro starts, detonations clearing mines)
        for ev in (obs.get("events") or []):
            k = ev.get("kind")
            if k == "mine_settled":
                self.remember_mine(float(ev.get("x", 0)), float(ev.get("y", 0)), ev.get("owner"), tick, rnd, S)
            elif k == "toro_charge_start":
                self.toro_start[ev.get("owner")] = tick
            elif k == "weapon_fired" and ev.get("owner") == my_id and ev.get("weapon") in ("bullet", "frag", "gatling", "homing", "remote"):
                # Own projectile spawns inside turret reach and is slower than tank+tip chase:
                # driving forward on the next two ticks makes the projectile (F+2) hit our own turret tip.
                self.no_fwd_until = max(self.no_fwd_until, tick + 1)
            elif k == "detonated" and ev.get("weapon") == "mine":
                self.clear_mine_near(float(ev.get("x", 0)), float(ev.get("y", 0)), 0.4 * S)

        def out(f=False, b=False, l=False, r=False, fire=False, thought=None, say=None):
            a = {"round": obs.get("round"), "tick": obs.get("tick"),
                 "forward": bool(f), "backward": bool(b), "left": bool(l),
                 "right": bool(r), "fire": bool(fire)}
            if thought is not None: a["thought"] = thought[:8]
            if say is not None: a["say"] = say[:64]
            self.prev_fire = bool(fire)
            return a

        if not me.get("alive", True):
            return out(thought="")

        mx, my = float(me["x"]), float(me["y"])
        mang = float(me.get("angle", 0))
        weapon = me.get("weapon") or "bullet"
        my_equip = equip_kind(me)
        my_shield_imp = equip_impacts(me) if my_equip == "shield" else None
        locked = bool(me.get("control_locked", False))

        enemies = [t for t in tanks if t.get("alive", True) and t.get("id") != my_id and (my_team is None or t.get("team") != my_team)]
        friends = [t for t in tanks if t.get("alive", True) and t.get("id") != my_id and my_team is not None and t.get("team") == my_team]
        if not enemies:
            # Round may be in aftermath: ricochet bullets are still lethal (both-dead = draw).
            # Keep dodging even with no enemy alive.
            urgent0, dodge0, label0, _t0 = self.assess_threats(mz, me, obs, tanks, by_id, enemies, friends, my_team, tick, S, unit, my_shield_imp)
            if urgent0 and dodge0 is not None:
                k5 = self.nav_toward(mz, me, dodge0[0], dodge0[1], urgent=True)
                return out(f=k5[0], b=k5[1], l=k5[2], r=k5[3], thought=label0 or "躲弹!")
            return out(thought="")

        # teammate target claims parsing
        for msg in (obs.get("team_msgs") or []):
            txt = msg.get("text", "") or ""
            frm = msg.get("from")
            import re as _re
            m = _re.search(r"打(\d+)号", txt)
            if m and frm is not None:
                self.claims[frm] = (int(m.group(1)), tick)

        # ---- remembered mines from visible mines list
        for mn in (obs.get("mines") or []):
            try:
                if mn.get("settled"):
                    self.remember_mine(float(mn["x"]), float(mn["y"]), mn.get("owner"), tick, rnd, S, dedupe=0.25 * S)
            except Exception:
                pass

        # ------------------------------------------------ remote missile steering (locked)
        projectiles = obs.get("projectiles") or []
        my_remote = me.get("my_rc_missile")
        remote_proj = None
        if isinstance(my_remote, dict) and my_remote:
            remote_proj = my_remote
        else:
            for p in projectiles:
                if p.get("kind") == "remote" and p.get("owner") == my_id:
                    remote_proj = p; break
        if remote_proj is not None and (locked or my_remote):
            tgt = self.pick_target(mz, me, enemies, by_id, my_team, tick, S, mx, my)
            if tgt is not None:
                rx, ry = float(remote_proj.get("x", mx)), float(remote_proj.get("y", my))
                rvx, rvy = float(remote_proj.get("vx", 0)), float(remote_proj.get("vy", 0))
                # steer missile: turn toward predicted enemy
                gx, gy = self.predict(mz, tgt, math.hypot(float(tgt["x"]) - rx, float(tgt["y"]) - ry) / (0.09 * S), cap_ticks=35)
                desired = ang_of(gx - rx, gy - ry)
                cur = ang_of(rvx, rvy) if (rvx or rvy) else float(remote_proj.get("angle", mang))
                diff = norm180(desired - cur)
                l = diff < -6; r = diff > 6
                return out(l=l, r=r, thought="遥控导弹", say=self.maybe_say("导弹我来控", tick, prio=1) if tick - self.last_say_tick > 60 else None)
            return out(thought="遥控导弹")

        # ------------------------------------------------ my frag detonation / handling
        my_frag = me.get("my_frag")
        frag_proj = None
        if isinstance(my_frag, dict) and my_frag:
            frag_proj = my_frag
        else:
            for p in projectiles:
                if p.get("kind") == "frag" and p.get("owner") == my_id:
                    frag_proj = p; break
        frag_detonate_now = False
        if frag_proj is not None:
            fx, fy = float(frag_proj.get("x", mx)), float(frag_proj.get("y", my))
            near_enemy = None; nd = 1e18
            for e in enemies:
                d = math.hypot(float(e["x"]) - fx, float(e["y"]) - fy)
                if d < nd: nd = d; near_enemy = e
            myd = math.hypot(mx - fx, my - fy)
            # teammate safety
            team_close = any(math.hypot(float(t["x"]) - fx, float(t["y"]) - fy) < 1.25 * S for t in friends)
            if near_enemy is not None and nd < 1.05 * S and myd > 1.85 * S and not team_close:
                frag_detonate_now = True
            # expired / heading away long: detonate if enemy within 1.6S
            if not frag_detonate_now and near_enemy is not None and nd < 1.55 * S and myd > 2.2 * S and not team_close:
                # only if frag moving away from enemy (dot(vel, to_enemy) < 0)
                fvx, fvy = float(frag_proj.get("vx", 0)), float(frag_proj.get("vy", 0))
                toex, toey = float(near_enemy["x"]) - fx, float(near_enemy["y"]) - fy
                if fvx * toex + fvy * toey < 0:
                    frag_detonate_now = True
            # ttl ending
            ttl = frag_proj.get("ticks_left")
            if ttl is not None and ttl <= 2 and myd > 1.2 * S:
                frag_detonate_now = True

        # ------------------------------------------------ target selection
        target = self.pick_target(mz, me, enemies, by_id, my_team, tick, S, mx, my)
        if target is None:
            return out(thought="追敌")
        tid = target.get("id")
        tx, ty = float(target["x"]), float(target["y"])
        dist_e = math.hypot(tx - mx, ty - my)
        my_cell = mz.cell(mx, my)
        bfs_me = mz.bfs(my_cell)
        tcell = mz.cell(tx, ty)
        bfs_dist_cells = bfs_me.get(tcell, 99)

        # ------------------------------------------------ threat assessment
        urgent, dodge_pt, threat_label, t_hit_min = self.assess_threats(
            mz, me, obs, tanks, by_id, enemies, friends, my_team, tick, S, unit, my_shield_imp)
        if frag_proj is not None and not frag_detonate_now:
            # keep away from own frag while waiting to detonate (unless urgent else)
            fx, fy = float(frag_proj.get("x", mx)), float(frag_proj.get("y", my))
            if math.hypot(mx - fx, my - fy) < 1.5 * S and not urgent:
                urgent = True; threat_label = "等引爆"
                dodge_pt = self.choose_dodge(mz, me, (fx, fy), (0.0, 0.0), S, tick)

        # ------------------------------------------------ crate decision
        crate_goal = self.crate_decision(mz, me, obs, enemies, friends, weapon, my_equip, tick, S, mx, my)
        # if we have a firing solution this tick we may still grab crate later; urgent dodge wins

        # decide action with priority: urgent dodge > weapon fire/aim > crate > hunt
        # (frag detonation press is combined with movement below)

        # ---------- helpers for aiming ----------
        def aim_angle_to(tgt, proj_speed_per_tick):
            # iterative intercept using predicted pos capped at wall
            gx, gy = float(tgt["x"]), float(tgt["y"])
            for _ in range(3):
                d = math.hypot(gx - mx, gy - my)
                tt = d / proj_speed_per_tick if proj_speed_per_tick > 0 else 0
                gx, gy = self.predict(mz, tgt, tt, cap_ticks=45)
            return ang_of(gx - mx, gy - my), (gx, gy)

        los_e = mz.los(mx, my, tx, ty, slack=0.05 * S)
        # unreachable target (disconnected maze region): siege at closest reachable cell, try ricochet shots
        siege = False
        if tcell not in bfs_me and bfs_me:
            _bc = min(bfs_me.keys(), key=lambda c: (c[0] - tcell[0]) ** 2 + (c[1] - tcell[1]) ** 2)
            siege = (my_cell == _bc)

        # ---------- weapon-specific aiming/firing ----------
        fire = False
        thought = "追敌"
        keys = None  # (f,b,l,r)
        want_special_press = False
        gatling_hold = False

        # edge helper: for rising-edge weapons, if prev_fire we must release this tick
        def special_press():
            nonlocal_keys = None
            return (not self.prev_fire)

        # TORO (equipment) takes over fire button when weapon==bullet
        toro_ready_to_fire = False
        if my_equip == "el_toro" and weapon == "bullet" and not urgent:
            # conditions: enemy ahead, aligned, within 2.4S, corridor-ish (los), no friend closer in corridor
            if los_e and dist_e < 2.5 * S and dist_e > 0.45 * S:
                desired_t = ang_of(tx - mx, ty - my)
                if abs(norm180(desired_t - mang)) < 12.0:
                    # friend in corridor?
                    blocked = False
                    for fr in friends:
                        fx_, fy_ = float(fr["x"]), float(fr["y"])
                        dfr = math.hypot(fx_ - mx, fy_ - my)
                        if dfr < dist_e and self.seg_point_dist(fx_, fy_, mx, my, tx, ty) < 0.30 * S:
                            blocked = True; break
                    # enemy not shielded-front? toro ram kills regardless of shield? ram is collision; shield only vs bullets.
                    if not blocked:
                        toro_ready_to_fire = True

        # compute desired aim depending on weapon
        aim_ang = None
        if weapon == "laser":
            aim_ang, _gp = aim_angle_to(target, 1.4 * S)
            thought = "激光瞄"
        elif weapon == "frag":
            aim_ang, _gp = aim_angle_to(target, 0.09 * S)
            thought = "破片瞄" if frag_proj is None else "等引爆"
        elif weapon == "gatling":
            aim_ang, _gp = aim_angle_to(target, 0.11 * S)
            thought = "加特林"
        elif weapon == "homing":
            aim_ang, _gp = aim_angle_to(target, 0.09 * S)
            thought = "追踪瞄"
        elif weapon == "remote":
            aim_ang, _gp = aim_angle_to(target, 0.09 * S)
            thought = "遥控瞄"
        elif weapon == "death_ray":
            # aim at predicted pos 16 ticks ahead (path fixed then)
            gx, gy = self.predict(mz, target, 16, cap_ticks=20)
            aim_ang = ang_of(gx - mx, gy - my)
            thought = "死光瞄"
        elif weapon == "mine":
            thought = "布雷"
            aim_ang = mang  # mine drops backward regardless
        else:
            aim_ang, _gp = aim_angle_to(target, 0.09 * S)
            thought = "瞄准中"

        if my_equip == "shield":
            thought = "有盾" if dist_e < 2.0 * S else thought

        # ----- firing solutions (only evaluated / acted on if not urgent, except bullet followup)
        fire_solution = False
        if not locked and (frag_proj is None or True) and not urgent:
            if weapon == "bullet" and my_equip != "el_toro":
                # require no-turn alignment for precision; tracer decides
                if (abs(norm180(aim_ang - mang)) < 10.0 and los_e) or (abs(norm180(aim_ang - mang)) < 10.0 and dist_e < 3.5 * S) or (abs(norm180(aim_ang - mang)) < 10.0 and siege):
                    victim, htick, _legs = self.trace_first_victim(mz, me, mang, by_id, S, max_ticks=85)
                    if victim is not None and victim != my_id and victim != "shield":
                        vt = by_id.get(victim)
                        if victim == tid or (vt is not None and vt in enemies):
                            fire_solution = True
                # hold-to-refire handled by setting fire True while solution persists
                if fire_solution:
                    fire = True; thought = "开火!"
            elif weapon == "laser":
                if abs(norm180(aim_ang - mang)) < 6.0:
                    victim, _l = self.laser_first_victim(mz, me, mang, by_id, S)
                    if victim is not None and victim != my_id:
                        vt = by_id.get(victim)
                        if vt is not None and vt in enemies:
                            fire_solution = True
                    if fire_solution and not self.prev_fire:
                        fire = True; thought = "激光!"
                    elif fire_solution and self.prev_fire:
                        fire = False  # release one tick for rising edge
            elif weapon == "frag":
                if frag_proj is not None:
                    if frag_detonate_now and not self.prev_fire:
                        fire = True; thought = "引爆!"
                    # if prev_fire (we held from launching) release unless detonating and prev was already false...
                    if frag_detonate_now and self.prev_fire:
                        fire = False  # release tick; next tick press (frag may move a bit, ok)
                else:
                    if abs(norm180(aim_ang - mang)) < 12.0 and dist_e > 0.8 * S:
                        # frag path should pass near predicted enemy: reuse bullet trace geometrically
                        if los_e:
                            fire_solution = True
                        else:
                            victim, htick, _legs = self.trace_first_victim(mz, me, mang, by_id, S, max_ticks=70)
                            if victim == tid:
                                fire_solution = True
                        if fire_solution and not self.prev_fire:
                            fire = True; thought = "破片!"
                        elif fire_solution and self.prev_fire:
                            fire = False
            elif weapon == "gatling":
                gstate = me.get("gatling") or {}
                spinning = gstate.get("spinning") or gstate.get("active")
                if abs(norm180(aim_ang - mang)) < 13.0 and dist_e < 4.2 * S and los_e:
                    # teammate in cone?
                    cone_blocked = False
                    for fr in friends:
                        fx_, fy_ = float(fr["x"]), float(fr["y"])
                        dang = abs(norm180(ang_of(fx_ - mx, fy_ - my) - mang))
                        if dang < 11.0 and math.hypot(fx_ - mx, fy_ - my) < dist_e + 0.3 * S:
                            cone_blocked = True; break
                    if not cone_blocked:
                        gatling_hold = True; fire = True; thought = "加特林转" if not spinning else "扫射!"
                elif spinning and abs(norm180(aim_ang - mang)) < 22.0 and los_e and dist_e < 4.2 * S:
                    gatling_hold = True; fire = True
            elif weapon == "homing":
                if abs(norm180(aim_ang - mang)) < 22.0 and 0.7 * S < dist_e < 5.5 * S and not self.prev_fire:
                    # check who would be nearest after 50 ticks straight/bounce
                    if self.homing_will_target(mz, me, mang, by_id, enemies, S):
                        fire = True; thought = "追踪!"
                        fire_solution = True
            elif weapon == "death_ray":
                if not self.prev_fire and not locked:
                    # predicted at +16 ticks along aim; enemy within cone of current angle
                    gx, gy = self.predict(mz, target, 16, cap_ticks=20)
                    dang = abs(norm180(ang_of(gx - mx, gy - my) - mang))
                    dfx, dfy = dir_of(mang)
                    # teammate corridor check (projected)
                    blocked = False
                    for fr in friends:
                        fgx, fgy = self.predict(mz, fr, 16, cap_ticks=20)
                        relx, rely = fgx - mx, fgy - my
                        along = relx * dfx + rely * dfy
                        per = abs(relx * (-dfy) + rely * dfx)
                        dalong_e = (gx - mx) * dfx + (gy - my) * dfy
                        if along > 0 and per < 0.28 * S and along < dalong_e + 0.4 * S:
                            blocked = True; break
                    # enemy shouldn't be able to instantly shoot us while we charge:
                    # if enemy bullet weapon, LOS, facing us, close -> don't charge
                    enemy_can_shoot = False
                    if (target.get("weapon") or "bullet") == "bullet" and los_e and dist_e < 3.0 * S:
                        if abs(norm180(ang_of(mx - tx, my - ty) - float(target.get("angle", 0)))) < 14.0:
                            enemy_can_shoot = True
                    if dang < 13.0 and dist_e < 6.0 * S and not blocked and not enemy_can_shoot:
                        fire = True; thought = "死光!"; fire_solution = True
            elif weapon == "remote":
                if not self.prev_fire and not locked:
                    dang = abs(norm180(aim_ang - mang))
                    # launch conditions: missile can turn 15deg/tick, so initial angle tolerance is generous.
                    # Avoid launching into a close enemy who is already aiming at us (we sit still while steering)
                    # unless point blank (missile arrives before their bullet can).
                    enemy_locked = bool(target.get("control_locked", False))
                    no_los = not los_e
                    # enemy aiming at us only blocks launch if they carry a fast projectile weapon;
                    # vs remote/death_ray/laser the launch is a race - first special wins.
                    enemy_fast_gun = (target.get("weapon") or "bullet") in ("bullet", "gatling", "frag")
                    enemy_aiming = enemy_fast_gun and los_e and abs(norm180(ang_of(mx - tx, my - ty) - float(target.get("angle", 0)))) < 16.0
                    point_blank = dist_e < 1.3 * S
                    if dang < 32.0 and dist_e < 6.5 * S and dist_e > 0.5 * S and (enemy_locked or no_los or point_blank or not enemy_aiming):
                        fire = True; thought = "导弹!"; fire_solution = True
            elif weapon == "mine":
                mines_left = me.get("mines_left", 0) or 0
                if mines_left > 0 and not self.prev_fire:
                    # lay when enemy behind us (mine drops backward) within 2.6S bfs-ish, or enemy close behind in euclid
                    rel = ang_of(tx - mx, ty - my)
                    behind = abs(norm180(rel - mang)) > 115.0
                    enemy_close_behind = behind and dist_e < 2.8 * S
                    # also lay at choke while hunting if enemy is 1-2 cells away behind wall corner? keep simple
                    if enemy_close_behind:
                        # ensure we are moving forward (away) this tick handled in movement
                        fire = True; thought = "身后布雷"; fire_solution = True

        if toro_ready_to_fire and not self.prev_fire and not locked:
            fire = True; thought = "蛮牛冲"; fire_solution = True
        elif toro_ready_to_fire and self.prev_fire:
            fire = False

        # ------------------------------------------------ movement + action assembly
        f = b = l = r = False
        say = None
        if urgent and dodge_pt is not None:
            # dodge steering (urgent allows creep/reverse)
            keys5 = self.nav_toward(mz, me, dodge_pt[0], dodge_pt[1], urgent=True)
            f, b, l, r, _diff = keys5
            thought = threat_label or "躲弹!"
            # still allow frag detonation press if conditions met (handled below)
            if frag_detonate_now and not self.prev_fire:
                fire = True; thought = "引爆!"
            # firing while dodging: only hold bullet fire if already aligned & solution (rare) - skip for safety
            fire = fire if frag_detonate_now else False
            if gatling_hold and not urgent:
                fire = True
        elif frag_proj is not None:
            # move away from frag to safe dist, angle free
            fx, fy = float(frag_proj.get("x", mx)), float(frag_proj.get("y", my))
            if math.hypot(mx - fx, my - fy) < 1.7 * S:
                pt = self.choose_dodge(mz, me, (fx, fy), (0.0, 0.0), S, tick)
                keys5 = self.nav_toward(mz, me, pt[0], pt[1], urgent=True)
                f, b, l, r, _d = keys5
            else:
                # hunt cautiously
                keys5 = self.nav_toward(mz, me, tx, ty)
                f, b, l, r, _d = keys5
            thought = "等引爆"
            if frag_detonate_now and not self.prev_fire:
                fire = True; thought = "引爆!"
            elif frag_detonate_now and self.prev_fire:
                fire = False
        elif locked:
            # death ray charging / laser firing etc: stay still (keys ignored by engine mostly)
            thought = "死光蓄力" if weapon == "death_ray" else thought
            fire = self.prev_fire if fire else False
        else:
            # combat stance if LOS (or bounce firing solution for bullet/frag)
            bounce_solution = False
            if weapon == "bullet" and fire_solution:
                bounce_solution = True
            if los_e or bounce_solution or siege:
                # turn to aim angle; radial distance control
                diff_aim = norm180(aim_ang - mang)
                l = diff_aim < -5.0; r = diff_aim > 5.0
                # don't turn on the firing tick for precision weapons
                if fire and weapon in ("bullet", "laser", "frag", "homing", "death_ray"):
                    if abs(diff_aim) > 5.0:
                        fire = False
                    else:
                        l = r = False
                # radial
                dmin, dmax = self.combat_band(weapon, my_equip, S)
                if weapon == "mine":
                    # keep moving: toward enemy if far, away if close; lay mines handled by fire flag
                    if dist_e > dmax:
                        f = True
                    elif dist_e < dmin:
                        # reverse away while facing enemy keeps mine drop behind?? mine goes backward from tank = toward enemy if facing enemy!
                        # To drop mine between us and pursuer we should face AWAY from enemy. Movement below handles hunt-turn.
                        f = True
                elif weapon in ("death_ray", "laser", "remote") and fire_solution:
                    pass  # stand and fire
                elif weapon == "gatling":
                    if dist_e > dmax: f = True
                    elif dist_e < dmin and abs(diff_aim) < 35: b = True
                    if gatling_hold and abs(diff_aim) > 22: fire = False
                else:
                    if siege:
                        pass  # hold choke cell, ricochet only
                    elif dist_e > dmax:
                        # move toward enemy only if facing roughly there
                        if abs(diff_aim) < 45: f = True
                    elif dist_e < dmin:
                        if abs(diff_aim) < 40: b = True
                    else:
                        # in band: after firing, step back while facing enemy (avoid mutual point-blank)
                        if self.prev_fire and dist_e < 2.2 * S and abs(diff_aim) < 40:
                            b = True
                if crate_goal is not None and not fire_solution and not los_e:
                    pass
                thought = thought if (fire or abs(diff_aim) < 20) else "瞄准中"
                # if aim wildly off and enemy close, prefer turning (already) and no radial move into wall
            elif crate_goal is not None:
                cx_, cy_ = crate_goal
                keys5 = self.nav_toward(mz, me, cx_, cy_)
                f, b, l, r, _d = keys5
                thought = "抢箱"
                fire = False
            elif weapon in ("remote", "death_ray") and dist_e < 5.5 * S:
                # aim through walls (remote steering / death ray pierces) while closing in (BFS move if roughly facing enemy)
                diff_aim = norm180(aim_ang - mang)
                l = diff_aim < -5.0; r = diff_aim > 5.0
                if abs(diff_aim) < 50.0 and fire_solution:
                    pass  # stand and launch/charge
                elif abs(diff_aim) < 55.0:
                    keys5 = self.nav_toward(mz, me, tx, ty)
                    fnav, bnav, _ln, _rn, _d = keys5
                    f = fnav; b = bnav
                    # keep aim turning keys (override nav turn)
                    l = diff_aim < -5.0; r = diff_aim > 5.0
                thought = "遥控瞄" if weapon == "remote" else "死光瞄"
                if fire_solution and abs(diff_aim) > 5.0 and weapon == "death_ray":
                    fire = False
            else:
                # hunt: navigate toward enemy (aim at enemy cell); if same cell & close, combat stance above via los usually
                keys5 = self.nav_toward(mz, me, tx, ty)
                f, b, l, r, _d = keys5
                thought = "追敌"
                # if very close but no LOS (around corner), keep cautious: no fire
                fire = False

        # mine weapon movement special: keep distance, face away, drop mines behind us
        if weapon == "mine" and not locked and not urgent:
            if dist_e < 3.1 * S:
                awayx = mx + (mx - tx) * 1.2; awayy = my + (my - ty) * 1.2
                keys5 = self.nav_toward(mz, me, awayx, awayy)
                f, b, l, r, _d = keys5
                thought = "布雷跑"
                fire = False  # laying decided below by facing check; re-decide next tick when facing away
                rel2 = ang_of(tx - mx, ty - my)
                if abs(norm180(rel2 - mang)) > 115.0 and not self.prev_fire and (me.get("mines_left", 0) or 0) > 0:
                    fire = True; thought = "身后布雷"

        # never chase our own just-fired projectile (see weapon_fired handling above)
        if tick <= self.no_fwd_until:
            f = False

        # stuck detection / escape
        self.hist.append((tick, mx, my))
        if len(self.hist) > 30: self.hist.pop(0)
        self.move_intent = bool(f or b)
        if tick < self.stuck_until:
            # escape phase: reverse then turn
            phase = self.stuck_phase
            if tick % 16 < 8:
                f = False; b = True
            else:
                # turn in place toward open side (alternate by id)
                side = (my_id % 2 == 0)
                l = side; r = not side; f = b = False
        elif self.move_intent and len(self.hist) >= 14:
            t0, x0, y0 = self.hist[-14]
            if tick - t0 >= 10 and math.hypot(mx - x0, my - y0) < 0.06 * S:
                # only if not already at a goal (dodge/combat band may legitimately stop: move_intent means we tried)
                self.stuck_until = tick + 16
                self.stuck_phase = 1
                self.stuck_point = (mx, my)
                thought = "倒车"

        # shield awareness: if shielded, be a bit bolder? handled in band.

        # ---------- say (team only, human readable) ----------
        if my_team is not None:
            say = self.team_say(me, target, crate_goal, fire, weapon, tick, thoughts=thought)
        else:
            say = None

        # target focus claim tracking for say
        return out(f=f, b=b, l=l, r=r, fire=fire, thought=thought, say=say)

    def combat_band(self, weapon, equip, S):
        if weapon == "gatling": return (0.9 * S, 2.3 * S)
        if weapon == "laser": return (1.4 * S, 3.2 * S)
        if weapon == "death_ray": return (1.8 * S, 5.0 * S)
        if weapon == "frag": return (1.3 * S, 3.0 * S)
        if weapon == "mine": return (1.2 * S, 3.0 * S)
        if equip == "el_toro": return (1.0 * S, 2.3 * S)
        if equip == "shield": return (0.9 * S, 2.2 * S)
        return (1.15 * S, 2.7 * S)

    def homing_will_target(self, mz, me, angle_deg, by_id, enemies, S):
        dx, dy = dir_of(angle_deg)
        mx = float(me["x"]) + dx * 0.28125 * S; my = float(me["y"]) + dy * 0.28125 * S
        sp = 0.09 * S
        legs = mz.trace_legs(mx, my, dx * sp, dy * sp, sp * 50)
        if legs:
            ex, ey = legs[-1][2], legs[-1][3]
        else:
            ex, ey = mx, my
        ecell = mz.cell(ex, ey)
        dmap = mz.bfs(ecell)
        best_id = None; bestd = 1 << 30
        for t in by_id.values():
            if not t.get("alive", True) or t.get("id") == me.get("id"): continue
            # predicted tank pos in 50 ticks is unknowable; use current cell distance
            c = mz.cell(float(t["x"]), float(t["y"]))
            d = dmap.get(c, 999)
            if d < bestd: bestd = d; best_id = t.get("id")
        tgt = self.target_id
        return best_id is not None and best_id in [e.get("id") for e in enemies]

    def pick_target(self, mz, me, enemies, by_id, my_team, tick, S, mx, my):
        if not enemies: return None
        my_cell = mz.cell(mx, my)
        bfs_me = mz.bfs(my_cell)
        # teammate positions for spread penalty
        friends = []
        if my_team is not None:
            friends = [t for t in by_id.values() if t.get("alive", True) and t.get("id") != me.get("id") and t.get("team") == my_team]
        best = None; bestscore = 1e18
        for e in enemies:
            ec = mz.cell(float(e["x"]), float(e["y"]))
            bd = bfs_me.get(ec, 99) * S + math.hypot(float(e["x"]) - mx, float(e["y"]) - my) * 0.25
            score = bd
            # focus claim bonus
            for frm, (ctid, ctick) in self.claims.items():
                if ctid == e.get("id") and tick - ctick < 80:
                    score -= 0.7 * S
            # spread: if a teammate is much closer to this enemy, slight penalty unless it's the only enemy
            if len(enemies) > 1:
                for fr in friends:
                    fd = mz.bfs(mz.cell(float(fr["x"]), float(fr["y"]))).get(ec, 99)
                    if fd + 1 < bfs_me.get(ec, 99):
                        score += 0.55 * S
                        break
            # threat: enemy aiming at me
            los = mz.los(mx, my, float(e["x"]), float(e["y"]), slack=0.05 * S)
            if los:
                dang = abs(norm180(ang_of(mx - float(e["x"]), my - float(e["y"])) - float(e.get("angle", 0))))
                if dang < 14.0:
                    score -= 0.5 * S
            if self.target_id == e.get("id"):
                score -= 0.35 * S  # stickiness
            if score < bestscore:
                bestscore = score; best = e
        if best is not None:
            self.target_id = best.get("id")
        return best

    def crate_decision(self, mz, me, obs, enemies, friends, weapon, my_equip, tick, S, mx, my):
        crates = obs.get("crates") or []
        if not crates or (obs.get("mode") == "item"):
            return None
        my_cell = mz.cell(mx, my)
        bfs_me = mz.bfs(my_cell)
        best = None; bestscore = 1e18
        for c in crates:
            try:
                cx, cy = float(c["x"]), float(c["y"])
            except Exception:
                continue
            cwpn = c.get("weapon") or c.get("item") or c.get("kind")
            ceq = c.get("equip") or c.get("equipment")
            # value judgement
            want = False
            if ceq == "shield":
                want = (my_equip != "shield")
            elif ceq == "el_toro":
                want = (weapon == "bullet" and my_equip is None)
            elif cwpn in ("laser", "frag", "gatling", "homing"):
                want = True
            elif cwpn in ("remote", "death_ray", "mine"):
                want = (weapon == "bullet")
            elif cwpn == "bullet":
                want = False
            elif cwpn is None and ceq is None:
                # unknown crate contents: take only if we just have bullet & no equip
                want = (weapon == "bullet" and my_equip is None)
            else:
                want = (weapon == "bullet")
            if not want:
                continue
            cc = mz.cell(cx, cy)
            myd = bfs_me.get(cc, 99) * S
            if myd >= 90 * S:
                myd = math.hypot(cx - mx, cy - my)  # unreachable in cell graph: euclid fallback
            # enemy race
            enemy_best = 1e9
            for e in enemies:
                dmap = mz.bfs(mz.cell(float(e["x"]), float(e["y"])))
                ed = dmap.get(cc, 99) * S
                if ed >= 90 * S:
                    ed = math.hypot(cx - float(e["x"]), cy - float(e["y"]))
                enemy_best = min(enemy_best, ed)
            # teammate race: let closer teammate take it if no enemy contest
            team_best = 1e9
            for fr in friends:
                dmap = mz.bfs(mz.cell(float(fr["x"]), float(fr["y"])))
                td = dmap.get(cc, 99) * S
                if td >= 90 * S:
                    td = math.hypot(cx - float(fr["x"]), cy - float(fr["y"]))
                team_best = min(team_best, td)
            if team_best + 0.5 * S < myd and enemy_best > team_best + 0.5 * S:
                continue
            if myd > enemy_best + 2.5 * S and myd > 2.5 * S:
                continue  # enemy will get it well before us; still contest if close behind
            score = myd + (0 if myd <= enemy_best + 0.5 * S else 1.5 * S)
            if score < bestscore:
                bestscore = score; best = (cx, cy)
        return best

    def remember_mine(self, x, y, owner, tick, rnd, S, dedupe=None):
        if dedupe is None: dedupe = 0.30 * S
        for m in self.mines_known:
            if m[4] == rnd and math.hypot(m[0] - x, m[1] - y) < dedupe:
                return
        self.mines_known.append((x, y, owner, tick, rnd))
        if len(self.mines_known) > 40:
            self.mines_known.pop(0)

    def clear_mine_near(self, x, y, r):
        self.mines_known = [m for m in self.mines_known if math.hypot(m[0] - x, m[1] - y) > r]

    def maybe_say(self, text, tick, prio=2, cooldown=60):
        if tick - self.last_say_tick < 6: return None
        key = text
        last = self.warn_cooldown.get(key, -10 ** 9)
        if tick - last < cooldown: return None
        self.warn_cooldown[key] = tick
        self.last_say_tick = tick
        return text

    def team_say(self, me, target, crate_goal, fire, weapon, tick, thoughts=None):
        # target switch claims (throttled)
        if target is not None and self.prev_fire is not None:
            tid = target.get("id")
            if tid != self.target_said and tick - self.last_target_say >= 45:
                s = self.maybe_say(f"我打{tid}号，集火", tick, cooldown=45)
                if s:
                    self.target_said = tid; self.last_target_say = tick
                    return s
        if fire and weapon == "laser":
            return self.maybe_say("激光要发了，躲开!", tick, cooldown=80)
        if fire and weapon == "death_ray":
            return self.maybe_say("死光要发，散开!", tick, cooldown=120)
        if crate_goal is not None and thoughts == "抢箱":
            return self.maybe_say("这箱我去捡", tick, cooldown=90)
        return None

    # ------------------------------------------------------------ threats core
    def assess_threats(self, mz, me, obs, tanks, by_id, enemies, friends, my_team, tick, S, unit, my_shield_imp):
        mx, my = float(me["x"]), float(me["y"])
        mang = float(me.get("angle", 0))
        urgent = False
        dodge_pt = None
        label = None
        tmin = 10 ** 9

        best_t = [10 ** 9]
        def consider(t_hit, avoid_pt, tdir, lab, horizon_urgent=35):
            nonlocal urgent, dodge_pt, label, tmin
            if t_hit is None: return
            if t_hit < tmin: tmin = t_hit
            if t_hit <= horizon_urgent and t_hit <= best_t[0]:
                best_t[0] = t_hit
                pt = self.choose_dodge(mz, me, avoid_pt, tdir, S, tick)
                urgent = True; dodge_pt = pt; label = lab

        shielded = (my_shield_imp is not None and my_shield_imp > 0)

        # --- normal bullets
        for bl in (obs.get("bullets") or []):
            bx, by = float(bl.get("x", 0)), float(bl.get("y", 0))
            bvx, bvy = float(bl.get("vx", 0)), float(bl.get("vy", 0))
            bsp = math.hypot(bvx, bvy)
            if bsp < 1e-9: continue
            d0 = math.hypot(mx - bx, my - by)
            horizon = 42
            if d0 > bsp * horizon + 0.35 * S:
                continue
            if shielded:
                horizon = 16  # shield bounces normal bullets; only care very close / impacts low
                if my_shield_imp and my_shield_imp > 1:
                    horizon = 10
            th, legs = self.bullet_threat_time(mz, me, bx, by, bvx, bvy, horizon, S)
            if th is not None:
                # avoid point: bullet path point at hit (approx my pos) -> use bullet pos + dir
                # threat dir = bullet velocity unit at hit approx current vel; use avoid = bullet pos
                consider(th, (bx, by), (bvx / bsp, bvy / bsp), "躲弹!", horizon_urgent=(35 if not shielded else 12))

        # --- projectiles
        for p in (obs.get("projectiles") or []):
            kind = p.get("kind")
            px, py = float(p.get("x", 0)), float(p.get("y", 0))
            pvx, pvy = float(p.get("vx", 0)), float(p.get("vy", 0))
            psp = math.hypot(pvx, pvy)
            if psp < 1e-9: continue
            d0 = math.hypot(mx - px, my - py)
            if kind == "fragment":
                if d0 > psp * 28 + 0.35 * S: continue
                th, _l = self.bullet_threat_time(mz, me, px, py, pvx, pvy, 28, S)
                if th is not None:
                    consider(th, (px, py), (pvx / psp, pvy / psp), "躲破片", 30)
            elif kind == "gatling":
                if p.get("owner") == me.get("id"): continue
                if d0 > psp * 32 + 0.35 * S: continue
                th, _l = self.bullet_threat_time(mz, me, px, py, pvx, pvy, 32, S)
                if th is not None:
                    consider(th, (px, py), (pvx / psp, pvy / psp), "躲子弹", 32)
            elif kind == "homing":
                if p.get("owner") == me.get("id"):
                    # own homing may come back if it locks onto us later; watch close passes
                    if d0 < 1.2 * S:
                        th, _l = self.bullet_threat_time(mz, me, px, py, pvx, pvy, 14, S)
                        if th is not None:
                            consider(th, (px, py), (pvx / psp, pvy / psp), "躲追踪", 14)
                    continue
                ttl = p.get("ticks_left")
                age = None if ttl is None else 250 - ttl
                targeted_me = (p.get("target") == me.get("id"))
                if targeted_me or (age is not None and age > 45):
                    # evasive: pick a cell 1-2 away increasing maze distance from projectile
                    if targeted_me or d0 < 3.5 * S:
                        pt = self.homing_escape_point(mz, me, (px, py), S)
                        if pt is not None:
                            urgent = True; dodge_pt = pt; label = "躲追踪"; tmin = min(tmin, 20)
                        continue
                if d0 > psp * 30 + 0.35 * S: continue
                th, _l = self.bullet_threat_time(mz, me, px, py, pvx, pvy, 30, S)
                if th is not None:
                    consider(th, (px, py), (pvx / psp, pvy / psp), "躲追踪", 30)
            elif kind == "remote":
                if p.get("owner") == me.get("id"): continue
                if d0 > psp * 36 + 0.35 * S: continue
                th, _l = self.bullet_threat_time(mz, me, px, py, pvx, pvy, 36, S)
                if th is not None:
                    pt = self.choose_dodge(mz, me, (px, py), (pvx / psp, pvy / psp), S, tick)
                    urgent = True; dodge_pt = pt; label = "躲导弹"; tmin = min(tmin, th)
            elif kind == "frag":
                if p.get("owner") == me.get("id"): continue
                # blast proximity
                if d0 < 1.5 * S:
                    pt = self.choose_dodge(mz, me, (px, py), (pvx / psp if psp else 0, pvy / psp if psp else 0), S, tick)
                    urgent = True; dodge_pt = pt; label = "躲破片弹"; continue
                if d0 > psp * 30 + 0.35 * S: continue
                th, _l = self.bullet_threat_time(mz, me, px, py, pvx, pvy, 30, S)
                if th is not None:
                    consider(th, (px, py), (pvx / psp, pvy / psp), "躲破片弹", 30)

        # --- lasers (active beams)
        for lz in (obs.get("lasers") or []):
            pts = lz.get("points") or []
            if not pts: continue
            # find nearest point
            bestd2 = 1e18; besti = -1
            for i, pt in enumerate(pts):
                try: px_, py_ = float(pt[0]), float(pt[1])
                except Exception: continue
                d2 = (mx - px_) ** 2 + (my - py_) ** 2
                if d2 < bestd2: bestd2 = d2; besti = i
            if besti >= 0 and bestd2 < (0.26 * S) ** 2:
                # direction along beam at nearest point
                i0 = max(0, besti - 1); i1 = min(len(pts) - 1, besti + 1)
                try:
                    ax_, ay_ = float(pts[i0][0]), float(pts[i0][1]); bx_, by_ = float(pts[i1][0]), float(pts[i1][1])
                except Exception:
                    ax_, ay_, bx_, by_ = mx, my, mx + 1, my
                vx = bx_ - ax_; vy = by_ - ay_; L = math.hypot(vx, vy) or 1.0
                pt = self.choose_dodge(mz, me, (float(pts[besti][0]), float(pts[besti][1])), (vx / L, vy / L), S, tick)
                urgent = True; dodge_pt = pt; label = "躲激光"
        # --- aimers of enemies (warning line 200u)
        for aim in self.parse_aimers(obs, me):
            pts = aim
            # nearest distance to polyline points (sampled)
            bestd2 = 1e18; bestpt = None
            for pt in pts:
                d2 = (mx - pt[0]) ** 2 + (my - pt[1]) ** 2
                if d2 < bestd2: bestd2 = d2; bestpt = pt
            if bestpt is not None and bestd2 < (0.24 * S) ** 2:
                # move off the aimer line: dodge away from nearest aimer point
                pt2 = self.choose_dodge(mz, me, bestpt, (0.0, 0.0), S, tick)
                if not urgent:
                    urgent = True; dodge_pt = pt2; label = "躲瞄线"
        # --- death rays
        for dr in (obs.get("death_rays") or []):
            owner = dr.get("owner")
            if owner == me.get("id"):
                continue
            org = dr.get("origin") or dr.get("from") or dr.get("start")
            end = dr.get("end") or dr.get("to")
            phase = dr.get("phase", "")
            ow = by_id.get(owner)
            if phase == "firing" and org and end:
                try:
                    ox, oy = float(org[0]), float(org[1]); ex, ey = float(end[0]), float(end[1])
                except Exception:
                    continue
                if self.seg_point_dist(mx, my, ox, oy, ex, ey) < 0.27 * S:
                    vx, vy = ex - ox, ey - oy; L = math.hypot(vx, vy) or 1.0
                    pt = self.choose_dodge(mz, me, (mx, my), (vx / L, vy / L), S, tick)
                    # dodge away from segment: choose_dodge avoid point is me; use midpoint instead
                    mid = ((ox + ex) / 2, (oy + ey) / 2)
                    pt = self.choose_dodge(mz, me, mid, (vx / L, vy / L), S, tick)
                    urgent = True; dodge_pt = pt; label = "躲死光"
            elif phase in ("charging", "warmup", "") and ow is not None:
                # enemy charging: if I'm ahead of them, move sideways
                eang = float(ow.get("angle", 0))
                rel = ang_of(mx - float(ow["x"]), my - float(ow["y"]))
                if abs(norm180(rel - eang)) < 20.0 and math.hypot(mx - float(ow["x"]), my - float(ow["y"])) < 5.0 * S:
                    pt = self.choose_dodge(mz, me, (float(ow["x"]), float(ow["y"])), dir_of(eang), S, tick)
                    if not urgent:
                        urgent = True; dodge_pt = pt; label = "躲死光"
        # --- toro chargers
        for e in enemies:
            st = self.toro_start.get(e.get("id"))
            if st is not None and tick - st <= 30:
                de = math.hypot(float(e["x"]) - mx, float(e["y"]) - my)
                if de < 3.5 * S and abs(norm180(ang_of(mx - float(e["x"]), my - float(e["y"])) - float(e.get("angle", 0)))) < 45.0:
                    pt = self.choose_dodge(mz, me, (float(e["x"]), float(e["y"])), dir_of(float(e.get("angle", 0))), S, tick)
                    urgent = True; dodge_pt = pt; label = "躲蛮牛"
            elif equip_kind(e) == "el_toro":
                de = math.hypot(float(e["x"]) - mx, float(e["y"]) - my)
                if de < 2.3 * S and abs(norm180(ang_of(mx - float(e["x"]), my - float(e["y"])) - float(e.get("angle", 0)))) < 25.0:
                    if not urgent:
                        pt = self.choose_dodge(mz, me, (float(e["x"]), float(e["y"])), dir_of(float(e.get("angle", 0))), S, tick)
                        urgent = True; dodge_pt = pt; label = "躲蛮牛"
        # --- mines: visible armed / remembered close
        for mn in (obs.get("mines") or []):
            try:
                mnx, mny = float(mn["x"]), float(mn["y"])
            except Exception:
                continue
            d = math.hypot(mx - mnx, my - mny)
            armed = mn.get("armed") or mn.get("countdown") or (mn.get("detonation_left") is not None)
            if armed and d < 1.1 * S:
                pt = self.choose_dodge(mz, me, (mnx, mny), (0.0, 0.0), S, tick)
                urgent = True; dodge_pt = pt; label = "躲地雷"
            elif mn.get("settled") and d < 0.48 * S:
                pt = self.choose_dodge(mz, me, (mnx, mny), (0.0, 0.0), S, tick)
                urgent = True; dodge_pt = pt; label = "躲地雷"
        for (mnx, mny, owner, atick, rnd) in self.mines_known:
            if owner == me.get("id"):
                # own mine: avoid stepping back onto it (but leaving is fine)
                if math.hypot(mx - mnx, my - mny) < 0.60 * S:
                    pt = self.choose_dodge(mz, me, (mnx, mny), (0.0, 0.0), S, tick)
                    if not urgent:
                        urgent = True; dodge_pt = pt; label = "躲地雷"
            else:
                if math.hypot(mx - mnx, my - mny) < 0.60 * S:
                    pt = self.choose_dodge(mz, me, (mnx, mny), (0.0, 0.0), S, tick)
                    urgent = True; dodge_pt = pt; label = "躲地雷"
        # --- point-blank aimed gun preemptive (only very close)
        for e in enemies:
            de = math.hypot(float(e["x"]) - mx, float(e["y"]) - my)
            if de < 0.95 * S and abs(norm180(ang_of(mx - float(e["x"]), my - float(e["y"])) - float(e.get("angle", 0)))) < 10.0:
                if mz.los(float(e["x"]), float(e["y"]), mx, my, slack=0.05 * S):
                    pt = self.choose_dodge(mz, me, (float(e["x"]), float(e["y"])), dir_of(float(e.get("angle", 0))), S, tick)
                    if not urgent:
                        urgent = True; dodge_pt = pt; label = "躲枪口"
        return urgent, dodge_pt, label, tmin

    def parse_aimers(self, obs, me):
        out = []
        aimers = obs.get("aimers") or []
        my_aimer = me.get("my_aimer")
        for a in aimers:
            pts = None
            if isinstance(a, list): pts = a
            elif isinstance(a, dict):
                if a.get("owner") == me.get("id"): continue
                pts = a.get("points") or a.get("line") or a.get("pts")
            if pts:
                conv = []
                for pt in pts:
                    try: conv.append((float(pt[0]), float(pt[1])))
                    except Exception: pass
                if conv: out.append(conv)
        return out

    def homing_escape_point(self, mz, me, proj_pos, S):
        mx, my = float(me["x"]), float(me["y"])
        mc = mz.cell(mx, my)
        pc = mz.cell(proj_pos[0], proj_pos[1])
        d_from_proj = mz.bfs(pc)
        # candidate cells within 2 steps with large distance from projectile
        best = None; bestscore = -1e18
        for c in [mc] + [mz.cell(mx + dx * S * 0.6, my + dy * S * 0.6) for dx in (-1, 0, 1) for dy in (-1, 0, 1)]:
            if c == mc: continue
            cx_, cy_ = mz.center(c)
            if not mz.point_wall_clear(cx_, cy_, 0.20 * S): continue
            sc = d_from_proj.get(c, 0) * S - math.hypot(cx_ - mx, cy_ - my) * 0.4
            if sc > bestscore:
                bestscore = sc; best = (cx_, cy_)
        return best

# ------------------------------------------------------------------- main ----
def main():
    bot = Bot()
    inp = sys.stdin.buffer
    outw = sys.stdout
    for raw in inp:
        if not raw.strip():
            continue
        try:
            obs = json.loads(raw.decode("utf-8", "replace"))
        except Exception:
            continue
        if obs.get("type") == "end":
            break
        try:
            act = bot.decide(obs)
        except Exception as e:
            # fallback: stop safely, never crash the seat
            try:
                sys.stderr.write(f"bot fallback: {e!r}\n")
            except Exception:
                pass
            act = {"round": obs.get("round"), "tick": obs.get("tick"),
                   "forward": False, "backward": False, "left": False,
                   "right": False, "fire": False, "thought": "待机"}
            bot.prev_fire = False
        outw.write(json.dumps(act, separators=(",", ":")) + "\n")
        outw.flush()

if __name__ == "__main__":
    main()
