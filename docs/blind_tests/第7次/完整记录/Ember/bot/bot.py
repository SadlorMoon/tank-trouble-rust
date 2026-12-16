#!/usr/bin/env python3
"""Strong TankTrouble bot: BFS maze navigation, raycast bank shots, dodging, all weapons."""
import json, math, sys, re
from collections import deque

INF = 10 ** 9

def norm180(a):
    return ((a + 180.0) % 360.0) - 180.0

def angle_to(x1, y1, x2, y2):
    return math.degrees(math.atan2(x2 - x1, -(y2 - y1))) % 360.0

def dir_vec(deg):
    r = math.radians(deg)
    return (math.sin(r), -math.cos(r))

def seg_aabb_t(x1, y1, x2, y2, minx, miny, maxx, maxy):
    dx = x2 - x1; dy = y2 - y1
    tmin = 0.0; tmax = 1.0
    if abs(dx) < 1e-12:
        if x1 < minx or x1 > maxx: return None
    else:
        ta = (minx - x1) / dx; tb = (maxx - x1) / dx
        if ta > tb: ta, tb = tb, ta
        tmin = max(tmin, ta); tmax = min(tmax, tb)
        if tmin > tmax: return None
    if abs(dy) < 1e-12:
        if y1 < miny or y1 > maxy: return None
    else:
        ta = (miny - y1) / dy; tb = (maxy - y1) / dy
        if ta > tb: ta, tb = tb, ta
        tmin = max(tmin, ta); tmax = min(tmax, tb)
        if tmin > tmax: return None
    return tmin

def seg_circle(x1, y1, x2, y2, cx, cy, r):
    """return (t_closest, dist) for point-segment"""
    dx = x2 - x1; dy = y2 - y1
    L2 = dx*dx + dy*dy
    if L2 < 1e-12:
        return 0.0, math.hypot(cx-x1, cy-y1)
    t = ((cx-x1)*dx + (cy-y1)*dy) / L2
    t = max(0.0, min(1.0, t))
    px = x1 + t*dx; py = y1 + t*dy
    return t, math.hypot(cx-px, cy-py)

class Bot:
    def __init__(self):
        self.round = None
        self.maze_key = None
        self.S = 128.0; self.W = 3; self.H = 3
        self.walls = []          # AABBs (minx,miny,maxx,maxy)
        self.blocked_edges = set()
        self.neighbors = []      # per cell list
        self.prev_fire = False
        self.last_tick_global = -1
        self.vel = {}            # id -> (vx_per_tick, vy)
        self.prev_pos = {}       # id -> (x,y,tick)
        self.my_prev_weapon = "bullet"
        self.my_prev_equip = None
        self.my_prev_mines_left = 3
        self.last_fire_by_action = {}
        self.last_bullet_fire_tick = -100
        self.bank_plan = None    # (angle, target_id, expiry_tick)
        self.bank_eval_tick = -100
        self.pos_hist = []       # (tick,x,y,moving)
        self.recovery_until = -1
        self.recovery_turn = 1
        self.last_recovery_end = -100
        self.remembered_mines = []  # (x,y,expiry_tick)
        self.pref_target = None
        self.pref_expiry = -1
        self.last_say_tick = -1000
        self.say_pending = None
        self.current_target = None
        self.fired_recent_thought_until = -1
        self.evade_point = None
        self.evade_until = -1

    # ---------- maze ----------
    def build_maze(self, maze):
        if not maze: return
        W = int(maze.get("width", 3)); H = int(maze.get("height", 3))
        S = float(maze.get("scale", self.S) or self.S)
        thick = float(maze.get("wall_thickness", 16.0) or 16.0)
        half = thick / 2.0
        raw = maze.get("walls") or []
        key = (W, H, round(S, 3), len(raw), tuple(raw[0]) if raw else None, tuple(raw[-1]) if raw else None)
        if key == self.maze_key:
            return
        self.maze_key = key; self.W = W; self.H = H; self.S = S
        self.thick = thick
        aabbs = []
        blocked = set()  # frozenset-ish pair (a,b) sorted cell idx
        for seg in raw:
            try:
                x1, y1, x2, y2 = [float(v) for v in seg[:4]]
            except Exception:
                continue
            minx = math.floor(min(x1, x2)) - half; maxx = math.floor(max(x1, x2)) + half
            miny = math.floor(min(y1, y2)) - half; maxy = math.floor(max(y1, y2)) + half
            aabbs.append((minx, miny, maxx, maxy))
            # grid edge blocking
            if abs(y1 - y2) < 0.6 and abs((y1 / S) - round(y1 / S)) < 0.05:
                gy = int(round(y1 / S))
                gx0 = int(math.floor(min(x1, x2) / S + 0.01)); gx1 = int(math.ceil(max(x1, x2) / S - 0.01))
                for gx in range(max(gx0, 0), min(gx1, W)):
                    if 0 < gy < H:
                        a = (gy - 1) * W + gx; b = gy * W + gx
                        blocked.add((a, b) if a < b else (b, a))
            elif abs(x1 - x2) < 0.6 and abs((x1 / S) - round(x1 / S)) < 0.05:
                gx = int(round(x1 / S))
                gy0 = int(math.floor(min(y1, y2) / S + 0.01)); gy1 = int(math.ceil(max(y1, y2) / S - 0.01))
                for gy in range(max(gy0, 0), min(gy1, H)):
                    if 0 < gx < W:
                        a = gy * W + (gx - 1); b = gy * W + gx
                        blocked.add((a, b) if a < b else (b, a))
        # outer border aabbs if missing visually: add bounds walls
        aabbs.append((-half-1, -half-1, W*S+half+1, half))
        aabbs.append((-half-1, H*S-half, W*S+half+1, H*S+half+1))
        aabbs.append((-half-1, -half-1, half, H*S+half+1))
        aabbs.append((W*S-half, -half-1, W*S+half+1, H*S+half+1))
        self.walls = aabbs
        self.blocked_edges = blocked
        neigh = []
        for cy in range(H):
            for cx in range(W):
                lst = []
                idx = cy * W + cx
                for nx, ny in ((cx+1, cy), (cx-1, cy), (cx, cy+1), (cx, cy-1)):
                    if 0 <= nx < W and 0 <= ny < H:
                        nidx = ny * W + nx
                        pair = (idx, nidx) if idx < nidx else (nidx, idx)
                        if pair not in blocked:
                            lst.append(nidx)
                neigh.append(lst)
        self.neighbors = neigh

    def cell_of(self, x, y):
        cx = int(x // self.S); cy = int(y // self.S)
        cx = max(0, min(self.W - 1, cx)); cy = max(0, min(self.H - 1, cy))
        return cy * self.W + cx

    def cell_center(self, idx):
        cx = idx % self.W; cy = idx // self.W
        return ((cx + 0.5) * self.S, (cy + 0.5) * self.S)

    def bfs(self, goals, avoid_cells=()):
        dist = [INF] * (self.W * self.H)
        dq = deque()
        avoid = set(avoid_cells)
        for g in goals:
            if 0 <= g < len(dist) and dist[g] != 0:
                dist[g] = 0; dq.append(g)
        while dq:
            c = dq.popleft()
            d = dist[c] + 1
            for n in self.neighbors[c]:
                if dist[n] != INF: continue
                if n in avoid: continue
                dist[n] = d; dq.append(n)
        return dist

    def path_waypoint(self, dist, my_cell, my_angle, exact_goal=None, exact_xy=None):
        """Return a steering point using gradient descent on dist (BFS from goal)."""
        if exact_xy is not None and dist[my_cell] <= 1:
            # same or adjacent cell: go exact if not blocked by a wall segment
            ex, ey = exact_xy
            mx, my = self.cell_center(my_cell)
            if not self.seg_blocked(mx, my, ex, ey, 0.0):
                return exact_xy
        if dist[my_cell] >= INF:
            return self.cell_center(my_cell)
        # walk down gradient
        cells = [my_cell]
        cur = my_cell
        for _ in range(self.W * self.H):
            best = None; best_key = None
            for n in self.neighbors[cur]:
                if dist[n] < dist[cur]:
                    cxx, cyy = self.cell_center(n)
                    mx, my = self.cell_center(cur)
                    want = angle_to(mx, my, cxx, cyy)
                    pen = abs(norm180(want - my_angle)) * 0.01
                    key = (dist[n], pen)
                    if best_key is None or key < best_key:
                        best_key = key; best = n
            if best is None: break
            cells.append(best); cur = best
            if dist[cur] == 0: break
        # next-cell waypoint (centre-to-centre avoids corner cutting); advance when close
        mx0, my0 = self.cell_center(my_cell)
        # distance from me to next cell centre is checked by caller via my pos unknown here:
        # cells[1] is adjacent; use it directly. Exact goal handled above for same/adjacent cell.
        if len(cells) >= 2:
            return self.cell_center(cells[1])
        if exact_xy is not None: return exact_xy
        return self.cell_center(my_cell)

    def seg_blocked(self, x1, y1, x2, y2, inflate=0.0):
        for (minx, miny, maxx, maxy) in self.walls:
            if seg_aabb_t(x1, y1, x2, y2, minx-inflate, miny-inflate, maxx+inflate, maxy+inflate) is not None:
                # ignore touches at endpoints that are exactly on wall corner? segment endpoints are cell centers, fine
                return True
        return False

    def seg_wall_hit(self, x1, y1, x2, y2, inflate=0.0):
        return self.seg_blocked(x1, y1, x2, y2, inflate)

    # ---------- raycast ----------
    def ray_nearest(self, px, py, dx, dy, maxd):
        best_t = INF; best_axis = 0
        for (minx, miny, maxx, maxy) in self.walls:
            tnear = -INF; tfar = INF; axis = 0
            ok = True
            if abs(dx) < 1e-12:
                if px < minx or px > maxx: continue
            else:
                ta = (minx - px) / dx; tb = (maxx - px) / dx
                lo = ta if ta < tb else tb; hi = tb if ta < tb else ta
                if lo > tnear:
                    tnear = lo; axis = 0
                tfar = min(tfar, hi)
            if abs(dy) < 1e-12:
                if py < miny or py > maxy: continue
            else:
                ta = (miny - py) / dy; tb = (maxy - py) / dy
                lo = ta if ta < tb else tb; hi = tb if ta < tb else ta
                if lo > tnear:
                    tnear = lo; axis = 1
                tfar = min(tfar, hi)
            if tnear > tfar or tfar < 0 or tnear > maxd or tnear >= best_t: continue
            if tnear < 1e-7: continue
            best_t = tnear; best_axis = axis
        if best_t == INF: return None
        return best_t, best_axis

    def trace_path(self, px, py, dx, dy, maxd, max_bounce=6):
        pts = [(px, py)]; pxx, pyy = px, py; ddx, ddy = dx, dy
        remaining = maxd
        for _ in range(max_bounce + 1):
            hit = self.ray_nearest(pxx, pyy, ddx, ddy, remaining)
            if hit is None:
                pts.append((pxx + ddx * remaining, pyy + ddy * remaining)); break
            t, axis = hit
            hx = pxx + ddx * t; hy = pyy + ddy * t
            pts.append((hx, hy))
            remaining -= t
            if remaining <= 1e-6 or _ == max_bounce: break
            if axis == 0: ddx = -ddx
            else: ddy = -ddy
            pxx = hx + ddx * 0.05; pyy = hy + ddy * 0.05
        return pts

    def tank_rect_hit_t(self, x1, y1, x2, y2, cx, cy, ang_deg):
        """segment vs body+turret oriented rects; returns t in [0,1] or None"""
        fx, fy = dir_vec(ang_deg)
        rx, ry = fx.copy() if False else (math.cos(math.radians(ang_deg)), math.sin(math.radians(ang_deg)))
        def to_local(px, py):
            dx = px - cx; dy = py - cy
            return (dx*rx + dy*ry, dx*fx + dy*fy)  # (across v, along u)
        ax, ay = to_local(x1, y1); bx, by = to_local(x2, y2)
        S = self.S; exp = 0.03 * S
        rects = [
            (-0.16775*S-exp, -0.12375*S-exp, 0.16775*S+exp, 0.3025*S+exp),   # turret: u -0.123..0.302 (v,u) order below
            (-0.16775*S-exp, -0.22275*S-exp, 0.16775*S+exp, 0.22275*S+exp),   # body
        ]
        # our local coords are (v=across, u=along); AABB slab expects (x=v,y=u); rect tuple is (vmin,umin,vmax,umax)
        best = None
        for (vmin, umin, vmax, umax) in rects:
            t = seg_aabb_t(ax, ay, bx, by, vmin, umin, vmax, umax)
            if t is not None and (best is None or t < best): best = t
        # fix turret across half width smaller: redo turret correctly (above used body width, slightly generous)
        return best

    def predicted_pos(self, tank, ticks):
        x = float(tank["x"]); y = float(tank["y"])
        vx, vy = self.vel.get(int(tank.get("id", -1)), (0.0, 0.0))
        if ticks <= 0 or (vx == 0 and vy == 0): return x, y
        px = x + vx * ticks; py = y + vy * ticks
        # cheap check: sampling along segment, reject if it crosses a blocked cell edge
        dist = math.hypot(px-x, py-y)
        steps = int(dist / (0.25 * self.S)) + 1
        if steps > 1:
            prev_cell = self.cell_of(x, y)
            for i in range(1, steps + 1):
                sx = x + (px-x) * i / steps; sy = y + (py-y) * i / steps
                c = self.cell_of(sx, sy)
                if c != prev_cell:
                    pair = (prev_cell, c) if prev_cell < c else (c, prev_cell)
                    if pair in self.blocked_edges:
                        return x, y
                    prev_cell = c
        return px, py

    def trace_shot(self, center, angle_deg, tanks, my_id, teams_map, weapon_kind="bullet", maxd_S=9.0):
        """Return dict(hit_id, dist, ticks, kind) earliest hit along path, or None.
        kind: 'enemy','teammate','self','shield','none'"""
        S = self.S
        dx, dy = dir_vec(angle_deg)
        sx = center[0] + dx * 0.28125 * S; sy = center[1] + dy * 0.28125 * S
        # muzzle inside wall?
        for (minx, miny, maxx, maxy) in self.walls:
            if minx < sx < maxx and miny < sy < maxy:
                return {"hit_id": None, "dist": 0.0, "ticks": 0.0, "kind": "wall", "tank": None}
        if weapon_kind == "laser":
            speed_w = 70.0 * S / 50.0; maxd = 11.2 * S; ignore_self = 0.14 * S
        elif weapon_kind == "gatling":
            speed_w = 5.5 * S / 50.0; maxd = 7.0 * S; ignore_self = 0.20 * S
        elif weapon_kind == "frag":
            speed_w = 4.5 * S / 50.0; maxd = 9.0 * S; ignore_self = 0.20 * S
        else:
            speed_w = 4.5 * S / 50.0; maxd = maxd_S * S; ignore_self = 0.22 * S
        pts = self.trace_path(sx, sy, dx, dy, maxd, max_bounce=6)
        first_seg_len = math.hypot(pts[1][0]-pts[0][0], pts[1][1]-pts[0][1]) if len(pts) > 1 else 0.0
        my_team = teams_map.get(my_id)
        cum = 0.0
        best = None  # (dist, tankdict, kindstr, seg_index)
        for i in range(len(pts) - 1):
            x1, y1 = pts[i]; x2, y2 = pts[i+1]
            seglen = math.hypot(x2-x1, y2-y1)
            if seglen < 1e-9: continue
            mid_ticks = (cum + seglen * 0.5) / speed_w
            for t in tanks:
                if not t.get("alive", True): continue
                tid = int(t.get("id", -1))
                if tid == my_id:
                    cx, cy = center
                else:
                    cx, cy = self.predicted_pos(t, mid_ticks)
                tang = float(t.get("angle", 0.0))
                # shield check (bullet only)
                hit_dist = None; hit_kind = None
                if weapon_kind == "bullet":
                    eq = t.get("equipment")
                    if isinstance(eq, dict) and eq.get("kind") == "shield":
                        rad = float(eq.get("radius", 0.7 * S) or 0.7 * S)
                        if rad < S * 0.7 and rad > 0: rad = 0.7 * S  # obs radius maybe diameter-ish; be safe generous block
                        tt, dd = seg_circle(x1, y1, x2, y2, cx, cy, rad)
                        if dd <= rad:
                            hit_dist = cum + tt * seglen; hit_kind = "shield"
                    if hit_kind is None and isinstance(t.get("equipment"), dict) and t["equipment"].get("kind") == "el_toro" and t["equipment"].get("phase") in ("charge", "running"):
                        # front approach?
                        fx, fy = dir_vec(tang)
                        # bullet comes from front if dot(dir, enemy_forward) < -0.3
                        if dx*fx + dy*fy < -0.3:
                            tt, dd = seg_circle(x1, y1, x2, y2, cx, cy, 0.35*S)
                            if dd <= 0.35*S:
                                hit_dist = cum + tt * seglen; hit_kind = "shield"
                if hit_kind is None:
                    tt = self.tank_rect_hit_t(x1, y1, x2, y2, cx, cy, tang)
                    if tt is not None:
                        hd = cum + tt * seglen
                        if tid == my_id and hd < ignore_self:
                            pass
                        else:
                            hit_dist = hd
                            if tid == my_id: hit_kind = "self"
                            elif my_team is not None and teams_map.get(tid) == my_team: hit_kind = "teammate"
                            else: hit_kind = "enemy"
                if hit_dist is not None and (best is None or hit_dist < best[0]):
                    best = (hit_dist, t, hit_kind, i)
            cum += seglen
            if best is not None and best[0] <= cum:
                break
        if best is None:
            return {"hit_id": None, "dist": cum, "ticks": cum/speed_w, "kind": "none", "tank": None,
                    "bounces": max(len(pts)-2, 0), "first_wall_dist": first_seg_len if len(pts) > 2 else INF}
        hd, ttank, kkind, segi = best
        return {"hit_id": int(ttank.get("id", -1)), "dist": hd, "ticks": hd/speed_w, "kind": kkind, "tank": ttank,
                "bounces": segi, "first_wall_dist": first_seg_len if segi >= 1 else INF}

    # ---------- movement ----------
    def drive_to(self, mx, my, ang, tx, ty, allow_reverse=True):
        dx = tx - mx; dy = ty - my
        dist = math.hypot(dx, dy)
        if dist < 0.07 * self.S:
            return (False, False, False, False)
        desired = angle_to(mx, my, tx, ty)
        diff = norm180(desired - ang)
        fwd = back = left = right = False
        if allow_reverse and abs(diff) > 150.0:
            back = True
            diff_rev = norm180(desired + 180.0 - ang)
            if diff_rev > 5.0: right = True
            elif diff_rev < -5.0: left = True
            return (fwd, back, left, right)
        if diff > 4.0: right = True
        elif diff < -4.0: left = True
        if abs(diff) < 72.0:
            fwd = True
        elif abs(diff) > 105.0 and allow_reverse:
            # turn in place is better than arc here
            pass
        return (fwd, back, left, right)

    def turn_toward(self, ang, desired):
        diff = norm180(desired - ang)
        if diff > 3.0: return (False, True)
        if diff < -3.0: return (True, False)
        return (False, False)

    # ---------- threats ----------
    def bullet_threat(self, obs, me):
        """Return (ticks_to_hit, dirx, diry, speed_w) of earliest imminent threat or None"""
        S = self.S
        mx = float(me["x"]); my = float(me["y"]); mang = float(me.get("angle", 0.0))
        best = None
        unit = S / 50.0
        cands = []
        for b in obs.get("bullets") or []:
            owner = int(b.get("owner", -1))
            vx = float(b.get("vx", 0.0)); vy = float(b.get("vy", 0.0))
            sp = math.hypot(vx, vy)
            if sp < 1e-6: continue
            # own just-fired bullet: skip while very fresh (ticks_left 249/250)
            if owner == int(obs.get("my_id", -1)) and int(b.get("ticks_left", 0)) >= 248:
                continue
            cands.append((vx/sp, vy/sp, sp, 38.0))
        # projectiles (fragments etc.): straight-line to first wall only (cheap, no bounce trace)
        myidr = int(obs.get("my_id", -1))
        for p in obs.get("projectiles") or []:
            kind = p.get("kind")
            if kind == "fragment":
                horizon = 22.0; rad = 0.32 * S
            elif kind in ("frag", "gatling", "homing", "remote"):
                own = int(p.get("owner", -1)) == myidr
                if own and kind in ("frag", "remote"):
                    continue
                if own and kind == "homing" and p.get("target") != myidr:
                    continue
                horizon = 20.0; rad = 0.34 * S
            else:
                continue
            vx = float(p.get("vx", 0.0)); vy = float(p.get("vy", 0.0))
            sp = math.hypot(vx, vy)
            if sp < 1e-6: continue
            if kind == "gatling" and int(p.get("ticks_left", 0)) >= 124:
                continue
            sx = float(p["x"]); sy = float(p["y"]); dx = vx/sp; dy = vy/sp
            # enemy homing locked onto us: it will curve to us, straight-line check misses it
            if kind == "homing" and int(p.get("owner", -1)) != myidr and p.get("target") == myidr:
                _dmiss = math.hypot(mx-sx, my-sy)
                if _dmiss < 3.5*S:
                    _t = _dmiss / sp
                    if best is None or _t < best[0]:
                        best = (_t, dx, dy, sp)
            maxd = horizon * sp
            hitw = self.ray_nearest(sx, sy, dx, dy, maxd)
            endd = hitw[0] if hitw is not None else maxd
            ex = sx + dx*endd; ey = sy + dy*endd
            tt, dd = seg_circle(sx, sy, ex, ey, mx, my, rad)
            if dd <= rad:
                chord = math.sqrt(max(rad*rad - dd*dd, 0.0))
                travel = max(tt*endd - chord, 0.0)
                t_hit = travel / sp
                if best is None or t_hit < best[0]:
                    best = (t_hit, dx, dy, sp)
        threats = []
        for b in obs.get("bullets") or []:
            owner = int(b.get("owner", -1))
            if owner == int(obs.get("my_id", -1)) and int(b.get("ticks_left", 0)) >= 248: continue
            vx = float(b.get("vx", 0.0)); vy = float(b.get("vy", 0.0)); sp = math.hypot(vx, vy)
            if sp < 1e-6: continue
            threats.append((float(b["x"]), float(b["y"]), vx/sp, vy/sp, sp, 38.0, 0.30*S))
        for (sx, sy, dx, dy, sp, horizon, rad) in threats:
            maxd = horizon * sp
            if math.hypot(mx-sx, my-sy) > maxd + rad + 0.3*S:
                continue
            pts = self.trace_path(sx, sy, dx, dy, maxd, max_bounce=3)
            cum = 0.0; hit_travel = None
            for i in range(len(pts)-1):
                x1, y1 = pts[i]; x2, y2 = pts[i+1]
                seglen = math.hypot(x2-x1, y2-y1)
                if seglen < 1e-9: continue
                tt, dd = seg_circle(x1, y1, x2, y2, mx, my, rad)
                # rect check
                tr = self.tank_rect_hit_t(x1, y1, x2, y2, mx, my, mang)
                cand_travel = None
                if dd <= rad:
                    # earliest point within circle approx: subtract chord half
                    chord = math.sqrt(max(rad*rad - dd*dd, 0.0))
                    cand_travel = cum + tt*seglen - chord
                if tr is not None:
                    rt = cum + tr*seglen
                    cand_travel = rt if cand_travel is None else min(cand_travel, rt)
                if cand_travel is not None:
                    hit_travel = max(cand_travel, 0.0); break
                cum += seglen
            if hit_travel is not None:
                t_hit = hit_travel / sp
                if best is None or t_hit < best[0]:
                    best = (t_hit, dx, dy, sp)
        # active lasers / death rays: immediate geometric threat
        for las in obs.get("lasers") or []:
            pts = las.get("points") or []
            for i in range(len(pts)-1):
                (x1, y1), (x2, y2) = pts[i], pts[i+1]
                tt, dd = seg_circle(float(x1), float(y1), float(x2), float(y2), mx, my, 0.30*S)
                if dd <= 0.30*S:
                    dx = x2-x1; dy = y2-y1; L = math.hypot(dx, dy) or 1.0
                    cand = (0.5, dx/L, dy/L, 70.0*unit)
                    if best is None or cand[0] < best[0]: best = cand
        for dr in obs.get("death_rays") or []:
            if dr.get("phase") != "firing": continue
            if int(dr.get("owner", -1)) == int(obs.get("my_id", -1)): continue
            org = dr.get("origin") or [mx, my]; end = dr.get("end") or org
            tt, dd = seg_circle(float(org[0]), float(org[1]), float(end[0]), float(end[1]), mx, my, 0.32*S)
            if dd <= 0.32*S:
                dx = float(end[0])-float(org[0]); dy = float(end[1])-float(org[1]); L = math.hypot(dx, dy) or 1.0
                cand = (1.0, dx/L, dy/L, 10.0)
                if best is None or cand[0] < best[0]: best = cand
        return best

    def dodge_point(self, mx, my, mang, threat, hint_dir=None):
        _, dx, dy, _sp = threat
        S = self.S
        cands = []
        for (px_, py_) in ((-dy, dx), (dy, -dx)):
            for dm in (0.32, 0.5, 0.75, 1.05):
                cands.append((mx + px_*dm*S, my + py_*dm*S))
        # run along bullet direction (away in same sense) and opposite
        for dm in (0.55, 0.9, 1.3):
            cands.append((mx + dx*dm*S, my + dy*dm*S))
            cands.append((mx - dx*dm*S, my - dy*dm*S))
        # neighbouring cell centers
        mc = self.cell_of(mx, my)
        for n in self.neighbors[mc]:
            cands.append(self.cell_center(n))
        best = None; best_score = -1e18
        for (tx, ty) in cands:
            if tx < 0.12*S or ty < 0.12*S or tx > self.W*S-0.12*S or ty > self.H*S-0.12*S:
                continue
            if self.seg_blocked(mx, my, tx, ty, 0.13*S):
                continue
            # perpendicular displacement from bullet line (line through me along bullet dir)
            perp_disp = abs((tx-mx)*(-dy) + (ty-my)*(dx)) / S
            want = angle_to(mx, my, tx, ty)
            raw = abs(norm180(want - mang))
            eff_turn = min(raw, abs(norm180(want + 180.0 - mang)))
            score = min(perp_disp, 0.5) * 3.0 - eff_turn * 0.004
            score -= math.hypot(tx-mx, ty-my) / S * 0.25
            # reward running along bullet direction (away ahead of it), penalise moving toward it
            _vx = tx-mx; _vy = ty-my; _L = math.hypot(_vx, _vy) or 1.0
            score += (_vx/_L*dx + _vy/_L*dy) * 1.1
            if hint_dir is not None:
                hx, hy = hint_dir
                vx = tx-mx; vy = ty-my; L = math.hypot(vx, vy) or 1.0
                score += (vx/L*hx + vy/L*hy) * 0.35
            # small bonus for ending near cell centre
            ccx, ccy = self.cell_center(self.cell_of(tx, ty))
            score -= math.hypot(tx-ccx, ty-ccy) / S * 0.15
            if score > best_score:
                best_score = score; best = (tx, ty)
        if best is None:
            fx, fy = dir_vec(mang)
            return (mx + fx*0.6*S, my + fy*0.6*S)
        return best

    def drive_aggressive(self, mx, my, mang, tx, ty):
        """Move immediately even at large angle: forward arc if within 125deg, else reverse."""
        dx = tx - mx; dy = ty - my
        if math.hypot(dx, dy) < 0.06 * self.S:
            return (False, False, False, False)
        desired = angle_to(mx, my, tx, ty)
        diff = norm180(desired - mang)
        fwd = back = left = right = False
        if abs(diff) > 125.0:
            back = True
            diff_rev = norm180(desired + 180.0 - mang)
            if diff_rev > 5.0: right = True
            elif diff_rev < -5.0: left = True
        else:
            fwd = True
            if diff > 4.0: right = True
            elif diff < -4.0: left = True
        return (fwd, back, left, right)

    # ---------- main tick ----------
    def act(self, obs):
        tick = int(obs.get("tick", 0)); rnd = obs.get("round", 1)
        if self.round != rnd:
            self.round = rnd
            self.vel = {}; self.prev_pos = {}; self.bank_plan = None
            self.remembered_mines = []; self.pos_hist = []
            self.last_bullet_fire_tick = -100; self.last_fire_by_action = {}
            self.pref_target = None; self.my_prev_weapon = "bullet"; self.my_prev_equip = None
            self.my_prev_mines_left = 3; self.last_recovery_end = -100; self.recovery_until = -1
            self.bank_eval_tick = -100; self.fired_recent_thought_until = -1
            self.evade_point = None; self.evade_until = -1
        self.build_maze(obs.get("maze") or {})
        S = self.S
        me = obs.get("me") or {}
        my_id = int(obs.get("my_id", me.get("id", 0)))
        tanks = obs.get("tanks") or []
        # velocity tracking
        for t in tanks:
            tid = int(t.get("id", -1))
            if tid < 0: continue
            x = float(t.get("x", 0.0)); y = float(t.get("y", 0.0))
            if tid in self.prev_pos:
                px_, py_, pt = self.prev_pos[tid]
                if pt == tick - 1 and rnd == self.round:
                    ovx, ovy = self.vel.get(tid, (0.0, 0.0))
                    nvx = x - px_; nvy = y - py_
                    if math.hypot(nvx, nvy) < 0.35 * S:
                        self.vel[tid] = (ovx*0.55 + nvx*0.45, ovy*0.55 + nvy*0.45)
                    else:
                        self.vel[tid] = (0.0, 0.0)
            self.prev_pos[tid] = (x, y, tick)
        if not me.get("alive", False):
            self.prev_fire = False
            return {"round": rnd, "tick": tick, "forward": False, "backward": False, "left": False, "right": False, "fire": False, "thought": ""}
        mx = float(me["x"]); my = float(me["y"]); mang = float(me.get("angle", 0.0))
        my_team = me.get("team")
        teams_map = {}
        for t in tanks:
            teams_map[int(t.get("id", -1))] = t.get("team", my_team if int(t.get("id", -1)) == my_id else None)
        teams_map[my_id] = my_team
        enemies = []
        teammates = []
        for t in tanks:
            tid = int(t.get("id", -1))
            if tid == my_id or not t.get("alive", False): continue
            if my_team is not None and t.get("team") == my_team:
                teammates.append(t)
            else:
                enemies.append(t)
        phase = obs.get("phase", "playing")
        weapon = me.get("weapon", "bullet") or "bullet"
        equip = me.get("equipment") if isinstance(me.get("equipment"), dict) else None
        equip_kind = equip.get("kind") if equip else None
        # teammate messages -> preferred target
        for msg in obs.get("team_msgs") or []:
            text = str(msg.get("text", ""))
            m = re.search(r"我打(\d)号", text)
            if m:
                self.pref_target = int(m.group(1)); self.pref_expiry = tick + 160
        # remembered mines
        mine_cells_avoid = set()
        for mn in obs.get("mines") or []:
            try:
                mnx = float(mn["x"]); mny = float(mn["y"])
            except Exception:
                continue
            if not any(math.hypot(mnx-a, mny-b) < 0.3*S for a, b, _e in self.remembered_mines):
                self.remembered_mines.append((mnx, mny, tick + 500))
        self.remembered_mines = [(a, b, e) for a, b, e in self.remembered_mines if e >= tick]
        # prune remembered mines that are dropped (settled invisible) but keep ours; use expiry only
        for (mnx, mny, _e) in self.remembered_mines:
            mine_cells_avoid.add(self.cell_of(mnx, mny))
        my_cell = self.cell_of(mx, my)
        mine_cells_avoid.discard(my_cell)
        # BFS from me
        enemy_cells = [self.cell_of(float(t["x"]), float(t["y"])) for t in enemies]
        dist_me = self.bfs([my_cell], avoid_cells=())
        # target selection
        target = None
        if enemies:
            def enemy_score(t):
                tid = int(t.get("id", -1))
                c = self.cell_of(float(t["x"]), float(t["y"]))
                d = dist_me[c]
                sc = d
                if self.pref_target == tid and tick <= self.pref_expiry: sc -= 2.5
                eq = t.get("equipment")
                if weapon == "bullet" and isinstance(eq, dict) and eq.get("kind") == "shield": sc += 2.0
                # direct LOS bonus
                if not self.seg_blocked(mx, my, float(t["x"]), float(t["y"]), 0.0): sc -= 1.0
                return sc
            target = min(enemies, key=enemy_score)
            self.current_target = int(target["id"]) if target else None
        # say events collected
        say_candidates = []
        if tick == 0 and my_team is not None:
            say_candidates.append("准备进攻")
        # weapon/equip acquisition messages
        wname_cn = {"laser": "激光", "frag": "破片弹", "gatling": "加特林", "homing": "追踪弹", "remote": "遥控弹", "death_ray": "死光", "mine": "地雷"}
        if weapon != self.my_prev_weapon and weapon in wname_cn:
            say_candidates.append(f"我有{wname_cn[weapon]}")
        if equip_kind is not None and equip_kind != self.my_prev_equip:
            if equip_kind == "shield": say_candidates.append("我有护盾")
            elif equip_kind == "el_toro": say_candidates.append("我有蛮牛")
        mines_left = int(me.get("mines_left", 0) or 0)
        if weapon == "mine" and mines_left < self.my_prev_mines_left:
            say_candidates.append("我放雷绕开")
        if target is not None and my_team is not None:
            # announce when our chosen target differs from last announced target: handled by throttle/priority low
            say_candidates.append(f"我打{int(target['id'])}号")

        # ---- helpers closed over state ----
        def pulse(action, cooldown):
            if self.prev_fire: return False
            last = self.last_fire_by_action.get(action, -1000)
            if tick - last < cooldown: return False
            return True
        def mark_fire(action):
            self.last_fire_by_action[action] = tick

        fwd = back = left = right = fire = False
        thought = "追敌人"
        moving_intentional = False
        # stuck tracking
        moving_now = False  # set later after keys chosen; use history of commands below

        threat = self.bullet_threat(obs, me) if phase != "frozen" else None
        imminent = threat is not None and threat[0] <= 24.0

        # ---------- remote missile steering ----------
        my_rc = me.get("my_rc_missile")
        my_dr = me.get("my_death_ray")
        if my_rc is not None and weapon == "remote":
            thought = "遥控导引"
            if target is not None:
                rx = float(my_rc["x"]); ry = float(my_rc["y"]); rang = float(my_rc.get("angle", mang))
                px_, py_ = self.predicted_pos(target, max(1.0, math.hypot(float(target["x"])-rx, float(target["y"])-ry) / (4.5*S/50.0)))
                want = angle_to(rx, ry, px_, py_)
                # missile coming back at us: steer it away from our tank first
                if math.hypot(rx-mx, ry-my) < 1.35*S:
                    want = angle_to(rx, ry, rx + (rx-mx), ry + (ry-my))
                diff = norm180(want - rang)
                # missile velocity direction lags command angle; steer by velocity dir if available
                mvx = float(my_rc.get("vx", 0.0)); mvy = float(my_rc.get("vy", 0.0))
                if math.hypot(mvx, mvy) > 1e-6:
                    vdir = math.degrees(math.atan2(mvx, -mvy)) % 360.0
                    diff = norm180(want - vdir)
                if diff > 6.0: right = True
                elif diff < -6.0: left = True
            return self.finish(obs, fwd, back, left, right, fire, thought, say_candidates, moving=False)

        # ---------- death ray in progress ----------
        if my_dr is not None and weapon == "death_ray":
            if my_dr.get("phase") == "firing": thought = "死光发射中"
            else: thought = "死光蓄力中"
            if target is not None:
                _px, _py = self.predicted_pos(target, 16.0)
                desired = angle_to(mx, my, _px, _py)
                left, right = self.turn_toward(mang, desired)
            return self.finish(obs, False, False, left, right, False, thought, say_candidates, moving=False)

        # ---------- aftermath: just survive ----------
        if phase == "aftermath":
            thought = "稳住别死"
            if threat is not None:
                tx, ty = self.dodge_point(mx, my, mang, threat, None)
                fwd, back, left, right = self.drive_aggressive(mx, my, mang, tx, ty)
                moving_intentional = fwd or back
            # else: stay completely still, no fire (moving could enter a bullet path)
            return self.finish(obs, fwd, back, left, right, False, thought, say_candidates, moving=moving_intentional)

        # ---------- imminent dodge ----------
        if imminent:
            thought = "躲弹"
            hint = None
            if target is not None:
                dist_goal = self.bfs([self.cell_of(float(target["x"]), float(target["y"]))], avoid_cells=mine_cells_avoid - {my_cell})
                wp = self.path_waypoint(dist_goal, my_cell, mang, exact_xy=(float(target["x"]), float(target["y"])))
                hx = wp[0]-mx; hy = wp[1]-my; L = math.hypot(hx, hy)
                if L > 1e-6: hint = (hx/L, hy/L)
            tx, ty = self.dodge_point(mx, my, mang, threat, hint)
            fwd, back, left, right = self.drive_aggressive(mx, my, mang, tx, ty)
            return self.finish(obs, fwd, back, left, right, False, thought, say_candidates, moving=(fwd or back))

        # ---------- el_toro running ----------
        if equip_kind == "el_toro" and equip.get("phase") in ("charge", "running"):
            thought = "蛮牛冲锋"
            if target is not None:
                desired = angle_to(mx, my, float(target["x"]), float(target["y"]))
                diff = norm180(desired - mang)
                if diff > 4.0: right = True
                elif diff < -4.0: left = True
            fwd = True
            return self.finish(obs, fwd, back, left, right, False, thought, say_candidates, moving=True)

        # ---------- frag projectile in flight (mine) ----------
        my_frag = me.get("my_frag")
        if my_frag is not None and weapon == "frag":
            thought = "破片待爆"
            fx = float(my_frag["x"]); fy = float(my_frag["y"])
            can_det = bool(my_frag.get("can_detonate", True))
            nearest_e = None; nearest_d = INF
            for t in enemies:
                dd = math.hypot(float(t["x"])-fx, float(t["y"])-fy)
                if dd < nearest_d: nearest_d = dd; nearest_e = t
            my_dist_frag = math.hypot(mx-fx, my-fy)
            wall_shields_me = self.seg_blocked(fx, fy, mx, my, 0.08*S)
            # stay out of the fragment cone: move perpendicular to frag velocity while unshielded
            fvx = float(my_frag.get("vx", 0.0)); fvy = float(my_frag.get("vy", 0.0)); fsp = math.hypot(fvx, fvy)
            _shield_dest = None
            if not wall_shields_me:
                _cands = []
                for _n in self.neighbors[my_cell]:
                    _cands.append(self.cell_center(_n))
                if fsp > 1e-6:
                    for _s in (1.0, -1.0):
                        for _dm in (0.55, 0.9):
                            _cands.append((mx + (-fvy/fsp)*_s*_dm*S, my + (fvx/fsp)*_s*_dm*S))
                for _cand in _cands:
                    if self.seg_blocked(fx, fy, _cand[0], _cand[1], 0.08*S) and not self.seg_blocked(mx, my, _cand[0], _cand[1], 0.13*S):
                        _shield_dest = _cand; break
            if _shield_dest is not None:
                fwd, back, left, right = self.drive_aggressive(mx, my, mang, _shield_dest[0], _shield_dest[1])
            elif not wall_shields_me and fsp > 1e-6:
                tx, ty = self.dodge_point(mx, my, mang, (0.0, fvx/fsp, fvy/fsp, fsp))
                fwd, back, left, right = self.drive_aggressive(mx, my, mang, tx, ty)
            elif my_dist_frag < 1.35 * S and not wall_shields_me:
                ax = mx - fx; ay = my - fy; L = math.hypot(ax, ay) or 1.0
                away = (mx + ax/L*0.8*S, my + ay/L*0.8*S)
                if not self.seg_blocked(mx, my, away[0], away[1], 0.16*S):
                    fwd, back, left, right = self.drive_aggressive(mx, my, mang, away[0], away[1])
                else:
                    tx, ty = self.dodge_point(mx, my, mang, (0.0, ax/L, ay/L, 1.0))
                    fwd, back, left, right = self.drive_aggressive(mx, my, mang, tx, ty)
            # else stay put (wall-shielded or far): do not creep into blast line
            if can_det and nearest_e is not None and nearest_d < 1.15*S and wall_shields_me:
                teammate_close = any(math.hypot(float(t["x"])-fx, float(t["y"])-fy) < nearest_d for t in teammates)
                teammate_in_line = any(math.hypot(float(t["x"])-fx, float(t["y"])-fy) < 3.0*S and not self.seg_blocked(fx, fy, float(t["x"]), float(t["y"]), 0.08*S) for t in teammates)
                if not teammate_close and not teammate_in_line and pulse("fragdet", 6):
                    fire = True; mark_fire("fragdet")
            return self.finish(obs, fwd, back, left, right, fire, thought, say_candidates, moving=(fwd or back))

        # enemy laser aimer / death-ray charging aimed at us: sidestep before it fires
        _pre_dodge = None
        for _aim in obs.get("aimers") or []:
            if int(_aim.get("owner", -1)) == my_id: continue
            _pts = _aim.get("points") or []
            for _i in range(len(_pts)-1):
                _x1, _y1 = float(_pts[_i][0]), float(_pts[_i][1]); _x2, _y2 = float(_pts[_i+1][0]), float(_pts[_i+1][1])
                _tt, _dd = seg_circle(_x1, _y1, _x2, _y2, mx, my, 0.35*S)
                if _dd <= 0.35*S:
                    _dx = _x2-_x1; _dy = _y2-_y1; _L = math.hypot(_dx, _dy) or 1.0
                    _pre_dodge = (_dx/_L, _dy/_L); break
            if _pre_dodge: break
        if _pre_dodge is None:
            for _dr in obs.get("death_rays") or []:
                if int(_dr.get("owner", -1)) == my_id or _dr.get("phase") != "charging": continue
                _org = _dr.get("origin") or [mx, my]
                _dd = math.hypot(mx-float(_org[0]), my-float(_org[1]))
                if _dd < 7.0*S and abs(norm180(angle_to(float(_org[0]), float(_org[1]), mx, my) - float(_dr.get("angle", 0.0)))) < 30.0:
                    _pre_dodge = dir_vec(float(_dr.get("angle", 0.0))); break
        if _pre_dodge is not None:
            tx, ty = self.dodge_point(mx, my, mang, (0.0, _pre_dodge[0], _pre_dodge[1], 5.0))
            fwd, back, left, right = self.drive_aggressive(mx, my, mang, tx, ty)
            return self.finish(obs, fwd, back, left, right, False, "躲弹", say_candidates, moving=(fwd or back))

        # ---------- crate selection ----------
        chosen_crate = None
        crates = obs.get("crates") or []
        if crates and target is not None:
            best_crate = None; best_crate_dist = INF
            for cr in crates:
                cw = cr.get("weapon"); ce = cr.get("equip")
                if cw is not None and weapon != "bullet": continue
                if cw is None and ce == "shield" and equip_kind == "shield": continue
                if cw is None and ce == "el_toro" and equip_kind == "el_toro": continue
                if cw is None and ce is None: continue
                ccell = self.cell_of(float(cr["x"]), float(cr["y"]))
                dist_c = self.bfs([ccell], avoid_cells=mine_cells_avoid-{my_cell, ccell})
                myd = dist_c[my_cell]
                if myd >= INF or myd > 7: continue
                enemy_best = INF
                for t in enemies:
                    dd = dist_c[self.cell_of(float(t["x"]), float(t["y"]))]
                    enemy_best = min(enemy_best, dd)
                team_best = INF
                for t in teammates:
                    dd = dist_c[self.cell_of(float(t["x"]), float(t["y"]))]
                    team_best = min(team_best, dd)
                if myd <= enemy_best + 1 and myd <= team_best and myd < best_crate_dist:
                    best_crate_dist = myd; best_crate = cr
            chosen_crate = best_crate

        # ---------- weapon-specific firing / positioning ----------
        # helper: enemy predicted aim angle
        def aim_angle_to(t):
            ex = float(t["x"]); ey = float(t["y"])
            d = math.hypot(ex-mx, ey-my)
            # iterate intercept with bullet speed
            spw = 4.5*S/50.0
            if weapon == "laser": spw = 70.0*S/50.0
            elif weapon == "gatling": spw = 5.5*S/50.0
            tt = d / spw
            px_, py_ = ex, ey
            for _ in range(2):
                px_, py_ = self.predicted_pos(t, tt)
                tt = math.hypot(px_-mx, py_-my) / spw
            return angle_to(mx, my, px_, py_), tt, (px_, py_)

        # el_toro initiation
        if equip_kind == "el_toro" and equip.get("phase") == "ready" and weapon == "bullet" and target is not None:
            ex = float(target["x"]); ey = float(target["y"]); dd = math.hypot(ex-mx, ey-my)
            aim, _tt, _p = aim_angle_to(target)
            _vx, _vy = self.vel.get(int(target["id"]), (0.0, 0.0))
            slow_enemy = math.hypot(_vx, _vy) < 0.055*S
            if 1.1*S < dd < 3.6*S and abs(norm180(aim-mang)) < 12.0 and slow_enemy and not self.seg_blocked(mx, my, ex, ey, 0.05*S):
                thought = "蛮牛冲锋"
                if pulse("toro", 30):
                    fire = True; mark_fire("toro")
                    return self.finish(obs, False, False, False, False, fire, thought, say_candidates, moving=False)

        # death_ray initiation
        if weapon == "death_ray" and target is not None:
            ex = float(target["x"]); ey = float(target["y"]); dd = math.hypot(ex-mx, ey-my)
            _px, _py = self.predicted_pos(target, 16.0)
            aim = angle_to(mx, my, _px, _py)
            adiff = abs(norm180(aim-mang))
            _vx, _vy = self.vel.get(int(target["id"]), (0.0, 0.0))
            _sp = math.hypot(_vx, _vy)
            _adx, _ady = dir_vec(aim)
            parallel = _sp < 1e-6 or abs((_vx*_adx+_vy*_ady)/_sp) > 0.8
            slow_enemy = _sp < 0.04*S or parallel
            teammate_ahead = False
            for t in teammates:
                ta = angle_to(mx, my, float(t["x"]), float(t["y"]))
                if abs(norm180(ta-mang)) < 20.0 and math.hypot(float(t["x"])-mx, float(t["y"])-my) < dd:
                    teammate_ahead = True; break
            enemy_aiming_me = False
            for t in enemies:
                ta = angle_to(float(t["x"]), float(t["y"]), mx, my)
                if abs(norm180(ta-float(t.get("angle", 0.0)))) < 15.0 and not self.seg_blocked(mx, my, float(t["x"]), float(t["y"]), 0.0):
                    if math.hypot(float(t["x"])-mx, float(t["y"])-my) < 2.2*S:
                        enemy_aiming_me = True
            if 1.2*S < dd < 5.0*S and adiff < 18.0 and slow_enemy and not teammate_ahead and not enemy_aiming_me and pulse("deathray", 60):
                thought = "死光蓄力中"
                fire = True; mark_fire("deathray")
                say_candidates.insert(0, "我放死光了")
                return self.finish(obs, False, False, False, False, fire, thought, say_candidates, moving=False)
            # position: rotate toward enemy, advance if far / wrong angle
            if dd > 1.6*S and adiff > 25.0:
                # navigate toward enemy cell
                goal = self.bfs([self.cell_of(ex, ey)], avoid_cells=mine_cells_avoid-{my_cell})
                wp = self.path_waypoint(goal, my_cell, mang, exact_xy=(ex, ey))
                fwd, back, left, right = self.drive_to(mx, my, mang, wp[0], wp[1])
                thought = "找死光位"
                return self.finish(obs, fwd, back, left, right, False, thought, say_candidates, moving=(fwd or back))
            else:
                left, right = self.turn_toward(mang, aim)
                thought = "死光瞄准"
                return self.finish(obs, False, False, left, right, False, thought, say_candidates, moving=False)

        # remote launch
        if weapon == "remote" and target is not None:
            ex = float(target["x"]); ey = float(target["y"]); dd = math.hypot(ex-mx, ey-my)
            aim, _tt, _p = aim_angle_to(target)
            adiff = abs(norm180(aim-mang))
            if dd > 0.9*S and adiff < 18.0 and pulse("remote", 40):
                thought = "遥控发射"
                fire = True; mark_fire("remote")
                return self.finish(obs, False, False, False, False, fire, thought, say_candidates, moving=False)
            # get into position facing enemy
            if dd > 1.4*S and adiff > 35.0:
                goal = self.bfs([self.cell_of(ex, ey)], avoid_cells=mine_cells_avoid-{my_cell})
                wp = self.path_waypoint(goal, my_cell, mang, exact_xy=(ex, ey))
                fwd, back, left, right = self.drive_to(mx, my, mang, wp[0], wp[1])
                thought = "遥控找位"
                return self.finish(obs, fwd, back, left, right, fire, thought, say_candidates, moving=(fwd or back))
            left, right = self.turn_toward(mang, aim)
            thought = "遥控瞄准"
            return self.finish(obs, False, False, left, right, False, thought, say_candidates, moving=False)

        # homing in flight: keep away from missile so it targets enemy, dodge if it targets us
        homing_proj = None
        for p in (obs.get("projectiles") or []):
            if int(p.get("owner", -1)) == my_id and p.get("kind") == "homing":
                homing_proj = p; break
        homing_flying = homing_proj is not None
        if homing_flying:
            thought = "追踪飞行中"
            hx = float(homing_proj["x"]); hy = float(homing_proj["y"])
            hvx = float(homing_proj.get("vx", 0.0)); hvy = float(homing_proj.get("vy", 0.0)); hsp = math.hypot(hvx, hvy)
            dist_me_missile = math.hypot(mx-hx, my-hy)
            if homing_proj.get("target") == my_id and hsp > 1e-6:
                tx, ty = self.dodge_point(mx, my, mang, (0.0, hvx/hsp, hvy/hsp, hsp))
                fwd, back, left, right = self.drive_aggressive(mx, my, mang, tx, ty)
                return self.finish(obs, fwd, back, left, right, False, thought, say_candidates, moving=(fwd or back))
            if dist_me_missile < 3.0*S and hsp > 1e-6 and not self.seg_blocked(hx, hy, mx, my, 0.08*S):
                tx, ty = self.dodge_point(mx, my, mang, (0.0, hvx/hsp, hvy/hsp, hsp))
                fwd, back, left, right = self.drive_aggressive(mx, my, mang, tx, ty)
                return self.finish(obs, fwd, back, left, right, False, thought, say_candidates, moving=(fwd or back))
            if dist_me_missile < 2.0*S:
                ax = mx-hx; ay = my-hy; L = math.hypot(ax, ay) or 1.0
                away = (mx + ax/L*0.8*S, my + ay/L*0.8*S)
                if not self.seg_blocked(mx, my, away[0], away[1], 0.13*S):
                    fwd, back, left, right = self.drive_aggressive(mx, my, mang, away[0], away[1])
                    return self.finish(obs, fwd, back, left, right, False, thought, say_candidates, moving=(fwd or back))
            return self.finish(obs, False, False, False, False, False, thought, say_candidates, moving=False)

        # mine laying while navigating (handled at navigation stage via flag)
        lay_mine_now = False
        if weapon == "mine" and target is not None and mines_left > 0:
            ex = float(target["x"]); ey = float(target["y"])
            dd_cells = dist_me[self.cell_of(ex, ey)]
            dist_e = math.hypot(ex-mx, ey-my)
            # enemy behind-ish or chasing: angle between my forward and to-enemy > 90 (enemy behind)
            to_enemy_ang = angle_to(mx, my, ex, ey)
            behind = abs(norm180(to_enemy_ang - mang)) > 85.0
            own_mine_far = all(math.hypot(mx-a, my-b) > 1.6*S for a, b, _e in self.remembered_mines if math.hypot(mx-a, my-b) < 10*S) or not self.remembered_mines
            if (1 <= dd_cells <= 6 or (behind and dist_e < 4.0*S)) and pulse("mine", 9):
                # spacing from last mine
                last_mine_d = min([math.hypot(mx-a, my-b) for a, b, _e in self.remembered_mines], default=INF)
                if last_mine_d > 0.7*S:
                    lay_mine_now = True

        # gatling special aiming/holding
        gat = me.get("gatling") or {}
        if weapon == "gatling" and target is not None:
            ex = float(target["x"]); ey = float(target["y"]); dd = math.hypot(ex-mx, ey-my)
            aim, _tt, _p = aim_angle_to(target)
            adiff = abs(norm180(aim-mang))
            los = not self.seg_blocked(mx, my, ex, ey, 0.0)
            spinning = bool(gat.get("spinning")) or int(gat.get("warmup_left", 0) or 0) > 0 or int(gat.get("shots_left", 0) or 0) > 0
            teammate_in_cone = any(abs(norm180(angle_to(mx, my, float(t["x"]), float(t["y"]))-mang)) < 10.0 for t in teammates)
            if spinning:
                thought = "加特林开火"
                left, right = self.turn_toward(mang, aim)
                fire = los and adiff < 35.0 and not teammate_in_cone
                # if currently spinning (warmup done) keep holding to shoot
                if gat.get("active") or int(gat.get("shots_left", 0) or 0) > 0:
                    fire = los and not teammate_in_cone
                # still warming up: keep holding so warmup is not cancelled by a brief LOS loss
                if int(gat.get("warmup_left", 0) or 0) > 0 and not teammate_in_cone:
                    fire = True
                if fire:
                    _r = self.trace_shot((mx, my), mang, tanks, my_id, teams_map, weapon_kind="gatling")
                    if _r["kind"] in ("self", "teammate"):
                        fire = False
                return self.finish(obs, False, False, left, right, fire, thought, say_candidates, moving=False)
            _gres = self.trace_shot((mx, my), mang, tanks, my_id, teams_map, weapon_kind="gatling") if los else {"kind": "none"}
            _gat_ok = _gres["kind"] not in ("self", "teammate")
            if los and adiff < 25.0 and dd > 0.8*S and dd < 5.0*S and _gat_ok and not teammate_in_cone and not self.prev_fire:
                thought = "加特林预热"
                fire = True
                return self.finish(obs, False, False, False, False, fire, thought, say_candidates, moving=False)
            if los and dd < 5.0*S:
                left, right = self.turn_toward(mang, aim)
                thought = "加特林瞄准"
                return self.finish(obs, False, False, left, right, False, thought, say_candidates, moving=False)
            # corridor facing: start warmup while advancing along the path toward the enemy
            _ddcells = dist_me[self.cell_of(ex, ey)]
            if _ddcells <= 4 and dd > 0.8*S and not self.prev_fire and not teammate_in_cone:
                _goal = self.bfs([self.cell_of(ex, ey)], avoid_cells=mine_cells_avoid-{my_cell})
                _wp = self.path_waypoint(_goal, my_cell, mang, exact_xy=(ex, ey))
                if abs(norm180(angle_to(mx, my, _wp[0], _wp[1]) - mang)) < 20.0:
                    _r = self.trace_shot((mx, my), mang, tanks, my_id, teams_map, weapon_kind="gatling")
                    if _r["kind"] not in ("self", "teammate"):
                        fwd, back, left, right = self.drive_to(mx, my, mang, _wp[0], _wp[1])
                        return self.finish(obs, fwd, back, left, right, True, "加特林预热", say_candidates, moving=(fwd or back))
            # else fall through to navigation

        # own laser active: stay still (do not drive into returning beam)
        if any(int(l.get("owner", -1)) == my_id for l in (obs.get("lasers") or [])):
            return self.finish(obs, False, False, False, False, False, "激光中", say_candidates, moving=False)

        # laser firing check (before generic navigation, but after dodge)
        if weapon == "laser" and target is not None and not homing_flying:
            res = self.trace_shot((mx, my), mang, tanks, my_id, teams_map, weapon_kind="laser")
            self_hit_d = INF
            if res["kind"] == "enemy":
                _no_enemy = [t for t in tanks if int(t.get("id", -1)) not in [int(e["id"]) for e in enemies]]
                _rs = self.trace_shot((mx, my), mang, _no_enemy, my_id, teams_map, weapon_kind="laser")
                if _rs["kind"] == "self":
                    self_hit_d = _rs["dist"]
            if res["kind"] == "enemy" and res["dist"] > 0.20*S and self_hit_d > res["dist"] + 1.2*S and pulse("laser", 16):
                thought = "激光开火"
                fire = True; mark_fire("laser")
                return self.finish(obs, False, False, False, False, fire, thought, say_candidates, moving=False)
            # if LOS, aim stationary; else navigate (fallthrough)
            ex = float(target["x"]); ey = float(target["y"])
            if not self.seg_blocked(mx, my, ex, ey, 0.0):
                aim, _tt, _p = aim_angle_to(target)
                if abs(norm180(aim-mang)) > 4.0:
                    left, right = self.turn_toward(mang, aim)
                    thought = "激光瞄准"
                    return self.finish(obs, False, False, left, right, False, thought, say_candidates, moving=False)

        # homing launch
        if weapon == "homing" and target is not None and not homing_flying:
            ex = float(target["x"]); ey = float(target["y"]); dd = math.hypot(ex-mx, ey-my)
            aim, _tt, _p = aim_angle_to(target)
            adiff = abs(norm180(aim-mang))
            # fire when facing enemy along LOS or along corridor toward enemy cell
            goal_tmp = self.bfs([self.cell_of(ex, ey)], avoid_cells=())
            wp_tmp = self.path_waypoint(goal_tmp, my_cell, mang, exact_xy=(ex, ey))
            wp_ang = angle_to(mx, my, wp_tmp[0], wp_tmp[1])
            facing_wp = abs(norm180(wp_ang-mang)) < 20.0
            if dd > 1.0*S and adiff < 15.0 and pulse("homing", 40):
                thought = "追踪发射"
                fire = True; mark_fire("homing")
                return self.finish(obs, False, False, False, False, fire, thought, say_candidates, moving=False)
            if dd > 1.0*S and facing_wp and dist_me[self.cell_of(ex, ey)] <= 4 and pulse("homing", 40):
                thought = "追踪发射"
                fire = True; mark_fire("homing")
                return self.finish(obs, False, False, False, False, fire, thought, say_candidates, moving=False)

        # ---------- bullet / frag shot planning ----------
        shot_plan_angle = None
        shot_res = None
        if weapon in ("bullet", "frag") and target is not None and not homing_flying:
            maxb = int(me.get("max_bullets", 5) or 5)
            liveb = int(me.get("live_bullets", 0) or 0)
            # validate existing bank plan
            if self.bank_plan is not None:
                p_ang, p_tid, p_exp = self.bank_plan
                if tick > p_exp or p_tid != int(target["id"]):
                    self.bank_plan = None
                else:
                    r = self.trace_shot((mx, my), p_ang, tanks, my_id, teams_map, weapon_kind=weapon)
                    if r["kind"] == "enemy" and not (r.get("bounces", 0) >= 1 and r.get("first_wall_dist", INF) < 1.05*S) and not (weapon == "frag" and r.get("bounces", 0) == 0 and r["dist"] < 2.2*S):
                        shot_plan_angle = p_ang; shot_res = r
                    else:
                        self.bank_plan = None
            if shot_plan_angle is None and liveb < maxb:
                # direct candidates first: angles near aim angle stepped by 10 from current grid
                aim, _tt, _p = aim_angle_to(target)
                cand_angles = []
                # grid multiples of 10 near aim
                base = round(aim / 10.0) * 10.0
                for k in (-2, -1, 0, 1, 2):
                    cand_angles.append((base + 10*k) % 360.0)
                # current +/- steps
                for k in range(-2, 3):
                    cand_angles.append((mang + 10*k) % 360.0)
                seen = set()
                best_cand = None; best_score = INF; best_res = None
                for ca in cand_angles:
                    keya = round(ca * 2) / 2.0
                    if keya in seen: continue
                    seen.add(keya)
                    r = self.trace_shot((mx, my), ca, tanks, my_id, teams_map, weapon_kind=weapon)
                    if r["kind"] == "enemy" and r["dist"] > 0.30*S and r["ticks"] < 90.0 and not (r.get("bounces", 0) >= 1 and r.get("first_wall_dist", INF) < 1.05*S) and not (weapon == "frag" and r.get("bounces", 0) == 0 and r["dist"] < 2.2*S):
                        rot = abs(norm180(ca - mang))
                        sc = r["ticks"] + rot * 0.08
                        if int(r["hit_id"]) != int(target["id"]): sc += 3.0
                        if sc < best_score:
                            best_score = sc; best_cand = ca; best_res = r
                if best_cand is not None:
                    shot_plan_angle = best_cand; shot_res = best_res
                    self.bank_plan = (best_cand, int(target["id"]), tick + 12)
                elif tick - self.bank_eval_tick >= 6 and len(tanks) <= 4:
                    # wider bank search every 4 ticks
                    self.bank_eval_tick = tick
                    for k in range(-7, 8):
                        ca = (mang + 10.0*k) % 360.0
                        if round(ca * 2) / 2.0 in seen: continue
                        r = self.trace_shot((mx, my), ca, tanks, my_id, teams_map, weapon_kind=weapon)
                        if r["kind"] == "enemy" and r["dist"] > 0.30*S and r["ticks"] < 85.0 and not (r.get("bounces", 0) >= 1 and r.get("first_wall_dist", INF) < 1.05*S) and not (weapon == "frag" and r.get("bounces", 0) == 0 and r["dist"] < 2.2*S):
                            rot = abs(norm180(ca - mang))
                            sc = r["ticks"] + rot * 0.10
                            if int(r["hit_id"]) != int(target["id"]): sc += 3.0
                            if sc < best_score:
                                best_score = sc; best_cand = ca; best_res = r
                    if best_cand is not None:
                        shot_plan_angle = best_cand; shot_res = best_res
                        self.bank_plan = (best_cand, int(target["id"]), tick + 18)

        # crate priority if not about to fire (rotation >2 ticks)
        crate_first = False
        if chosen_crate is not None and shot_plan_angle is None:
            crate_first = True
        if chosen_crate is not None and shot_plan_angle is not None and abs(norm180(shot_plan_angle-mang)) > 25.0:
            crate_first = True

        # shoot-and-scoot: leave the firing line while our bullet is in flight
        if weapon == "bullet" and self.evade_point is not None and tick <= self.evade_until and tick >= self.last_bullet_fire_tick + 3 and target is not None:
            _ready = shot_plan_angle is not None and abs(norm180(shot_plan_angle - mang)) <= 3.0
            _own_bullet_alive = any(int(b.get("owner", -1)) == my_id for b in (obs.get("bullets") or []))
            if not _ready and _own_bullet_alive:
                _tx, _ty = self.evade_point
                if math.hypot(_tx-mx, _ty-my) < 0.16*S:
                    self.evade_point = None
                else:
                    fwd, back, left, right = self.drive_aggressive(mx, my, mang, _tx, _ty)
                    return self.finish(obs, fwd, back, left, right, False, "射后转移", say_candidates, moving=(fwd or back))
            elif not _own_bullet_alive:
                self.evade_point = None

        # enemy already aiming at us with LOS: sidestep / break LOS before they fire
        if target is not None:
            ready_fire = shot_plan_angle is not None and abs(norm180(shot_plan_angle - mang)) <= 3.0
            if not ready_fire and shot_plan_angle is not None and shot_res is not None:
                # race: we can finish rotating and our bullet arrives before theirs would
                _rot = abs(norm180(shot_plan_angle - mang))
                if _rot <= 20.0 and target is not None:
                    _dd = math.hypot(float(target["x"])-mx, float(target["y"])-my)
                    if shot_res["ticks"] + _rot/10.0 < _dd / (4.5*S/50.0):
                        ready_fire = True
            if not ready_fire:
                for e in enemies:
                    if e.get("weapon") in ("mine", "death_ray"): continue
                    exx = float(e["x"]); eyy = float(e["y"]); dd_e = math.hypot(exx-mx, eyy-my)
                    if dd_e > 3.2*S or dd_e < 0.4*S: continue
                    if self.seg_blocked(mx, my, exx, eyy, 0.0): continue
                    ea = float(e.get("angle", 0.0))
                    if abs(norm180(angle_to(exx, eyy, mx, my) - ea)) < 14.0:
                        edx, edy = dir_vec(ea)
                        fake = (dd_e / (4.5*S/50.0), edx, edy, 4.5*S/50.0)
                        tx, ty = self.dodge_point(mx, my, mang, fake, None)
                        perp_disp = abs((tx-mx)*(-edy) + (ty-my)*(edx)) / S
                        if perp_disp < 0.22:
                            tx = mx - edx*0.9*S; ty = my - edy*0.9*S
                            if self.seg_blocked(mx, my, tx, ty, 0.13*S):
                                tx, ty = self.dodge_point(mx, my, mang, fake, None)
                        fwd, back, left, right = self.drive_aggressive(mx, my, mang, tx, ty)
                        return self.finish(obs, fwd, back, left, right, False, "躲弹", say_candidates, moving=(fwd or back))

        # ---------- act on shot plan ----------
        if shot_plan_angle is not None and not crate_first and weapon in ("bullet", "frag"):
            rot_needed = abs(norm180(shot_plan_angle - mang))
            # fire when aligned (re-trace with actual angle)
            if rot_needed <= 3.0:
                r = self.trace_shot((mx, my), mang, tanks, my_id, teams_map, weapon_kind=weapon)
                if r["kind"] == "enemy" and r["dist"] > 0.28*S and not (r.get("bounces", 0) >= 1 and r.get("first_wall_dist", INF) < 1.05*S) and not (weapon == "frag" and r.get("bounces", 0) == 0 and r["dist"] < 2.2*S):
                    cooldown = 9 if weapon == "bullet" else 4
                    action = "bullet" if weapon == "bullet" else "frag"
                    if pulse(action, cooldown):
                        thought = "开火了" if weapon == "bullet" else "破片发射"
                        fire = True; mark_fire(action)
                        if weapon == "bullet":
                            self.last_bullet_fire_tick = tick
                            self.fired_recent_thought_until = tick + 2
                            _fdx, _fdy = dir_vec(mang)
                            _ev = None
                            for _s in (1.0, -1.0):
                                _cand = (mx + (-_fdy)*_s*0.75*S, my + (_fdx)*_s*0.75*S)
                                if 0.12*S < _cand[0] < self.W*S-0.12*S and 0.12*S < _cand[1] < self.H*S-0.12*S and not self.seg_blocked(mx, my, _cand[0], _cand[1], 0.13*S):
                                    _ev = _cand; break
                            self.evade_point = _ev; self.evade_until = tick + 9
                        return self.finish(obs, False, False, False, False, fire, thought, say_candidates, moving=False)
                else:
                    self.bank_plan = None
                    rot_needed = 999.0
            if rot_needed <= 60.0 and rot_needed > 3.0:
                # stand and rotate to aim (if enemy not too far in BFS terms)
                # if target far away (cells >6) keep navigating while rotating if rotation small
                td = dist_me[self.cell_of(float(target["x"]), float(target["y"]))]
                if td <= 7 or rot_needed <= 20.0:
                    left, right = self.turn_toward(mang, shot_plan_angle)
                    # bank vs direct thought
                    aim_direct, _t2, _p2 = aim_angle_to(target)
                    thought = "绕墙打" if abs(norm180(shot_plan_angle-aim_direct)) > 18.0 else "瞄准中"
                    return self.finish(obs, False, False, left, right, False, thought, say_candidates, moving=False)

        # ---------- navigation ----------
        goal_xy = None; goal_cell = None
        if crate_first and chosen_crate is not None:
            thought = "抢道具"
            goal_xy = (float(chosen_crate["x"]), float(chosen_crate["y"]))
            goal_cell = self.cell_of(goal_xy[0], goal_xy[1])
        elif target is not None:
            ex = float(target["x"]); ey = float(target["y"])
            goal_xy = (ex, ey); goal_cell = self.cell_of(ex, ey)
            if weapon == "mine" and lay_mine_now:
                thought = "放雷了"
            elif equip_kind == "shield":
                thought = "有盾冲锋"
            elif homing_flying:
                thought = "追踪飞行中"
            else:
                thought = "追敌人"
        else:
            thought = "巡逻中"
            goal_xy = self.cell_center(my_cell); goal_cell = my_cell

        # stuck detection based on history (entries appended in finish with final keys)
        stuck = False
        if tick > self.last_recovery_end + 15 and tick > self.recovery_until and len(self.pos_hist) >= 12:
            past = None; fb_count = 0
            for ent in self.pos_hist:
                if ent[0] == tick - 12:
                    past = ent
                if ent[0] > tick - 12 and len(ent) > 4 and ent[4]:
                    fb_count += 1
            if past is not None and fb_count >= 3 and math.hypot(mx-past[1], my-past[2]) < 0.07*S:
                stuck = True
        if stuck:
            self.recovery_until = tick + 11
            self.recovery_turn = 1 if (my_id % 2 == 0) else -1
            self.last_recovery_end = tick + 11
        if tick <= self.recovery_until:
            thought = "脱困中"
            back = True
            if self.recovery_turn > 0: right = True
            else: left = True
            moving_intentional = True
            return self.finish(obs, False, back, left, right, False, thought, say_candidates, moving=True)

        if goal_cell is not None:
            dist_goal = self.bfs([goal_cell], avoid_cells=mine_cells_avoid-{my_cell, goal_cell})
            if dist_goal[my_cell] >= INF:
                dist_goal = self.bfs([goal_cell], avoid_cells=())
            wp = self.path_waypoint(dist_goal, my_cell, mang, exact_xy=goal_xy)
            # if close to exact goal and it's enemy, don't drive into point blank; stop at ~0.5S (shot plan will handle)
            if target is not None and not crate_first:
                dd = math.hypot(goal_xy[0]-mx, goal_xy[1]-my)
                if dd < 0.45*S and weapon == "bullet":
                    # turn to face enemy instead of driving in
                    desired = angle_to(mx, my, goal_xy[0], goal_xy[1])
                    left, right = self.turn_toward(mang, desired)
                    return self.finish(obs, False, False, left, right, False, "贴脸瞄准", say_candidates, moving=False)
            fwd, back, left, right = self.drive_to(mx, my, mang, wp[0], wp[1])
            moving_intentional = bool(fwd or back)
            # mine laying pulse while moving forward
            if lay_mine_now and weapon == "mine" and not self.prev_fire:
                fire = True; mark_fire("mine")
                thought = "放雷了"
            # if aiming at enemy while navigating and LOS appears, prefer turning when angle to enemy close?
            return self.finish(obs, fwd, back, left, right, fire, thought, say_candidates, moving=moving_intentional)
        return self.finish(obs, False, False, False, False, False, thought, say_candidates, moving=False)

    def finish(self, obs, fwd, back, left, right, fire, thought, say_cands, moving=False):
        tick = int(obs.get("tick", 0))
        # post-bullet-fire forward restriction: tick+2 after bullet fire must not be forward
        if tick == self.last_bullet_fire_tick + 2 and fwd:
            fwd = False
        elif tick == self.last_bullet_fire_tick + 1 and fwd:
            # prefer not forward; convert to backward (safe even if both were fwd, now only 1 fwd avoided)
            fwd = False; back = True
        # record moving history (for stuck detection we already append in nav branch; append generic here if missing)
        # Avoid double append complexity: history appended only in navigation branch; record intent here for other branches by appending if last entry tick != tick
        if not self.pos_hist or self.pos_hist[-1][0] != tick:
            me = obs.get("me") or {}
            try:
                anykey = bool(fwd or back or left or right)
                self.pos_hist.append((tick, float(me["x"]), float(me["y"]), anykey, bool(fwd or back)))
                if len(self.pos_hist) > 40: self.pos_hist = self.pos_hist[-40:]
            except Exception:
                pass
        # say throttle: at least 45 ticks, pick highest priority (first in list is highest as inserted; target is appended last)
        say = None
        me = obs.get("me") or {}
        if me.get("team") is not None and say_cands:
            if tick - self.last_say_tick >= 45:
                say = say_cands[0][:64]
                self.last_say_tick = tick
        # update prev weapon/equip/mines for next tick messages
        w = me.get("weapon", "bullet")
        self.my_prev_weapon = w
        eq = me.get("equipment") if isinstance(me.get("equipment"), dict) else None
        self.my_prev_equip = (eq.get("kind") if eq else None)
        self.my_prev_mines_left = int(me.get("mines_left", self.my_prev_mines_left) or 0)
        self.prev_fire = bool(fire)
        if thought and len(thought) > 8: thought = thought[:8]
        out = {"round": obs.get("round"), "tick": tick, "forward": bool(fwd), "backward": bool(back),
               "left": bool(left), "right": bool(right), "fire": bool(fire), "thought": thought}
        if say: out["say"] = say
        return out

def main():
    bot = Bot()
    out = sys.stdout
    for line in sys.stdin:
        if not line.strip(): continue
        try:
            obs = json.loads(line)
        except Exception:
            continue
        if obs.get("type") == "end":
            break
        try:
            action = bot.act(obs)
        except Exception:
            # never crash: safe stop, echo round/tick
            action = {"round": obs.get("round"), "tick": obs.get("tick"), "forward": False, "backward": False, "left": False, "right": False, "fire": False, "thought": "故障停"}
            bot.prev_fire = False
        out.write(json.dumps(action, ensure_ascii=False) + "\n"); out.flush()

if __name__ == "__main__":
    main()
