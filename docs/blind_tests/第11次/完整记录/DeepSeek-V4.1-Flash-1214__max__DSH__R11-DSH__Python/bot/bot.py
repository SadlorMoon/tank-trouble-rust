#!/usr/bin/env python3
"""Tank Trouble Pure-4399 bot: exact-sim aiming/dodging + mode/team handling."""
import gc
import json
import math
import os
import sys
import time
from pathlib import Path

gc.disable()

_HERE = Path(__file__).resolve().parent
for _cand in (_HERE, Path.cwd(), Path.cwd() / "sdk", _HERE.parent / "sdk"):
    if (_cand / "sim_client.py").is_file():
        sys.path.insert(0, str(_cand))
        break
from sim_client import SimClient  # noqa: E402

try:
    sim = SimClient()
    RULES = sim.rules()
except Exception:  # pragma: no cover
    sim = None
    RULES = {}

F, B, L, R, FIRE = 1, 2, 4, 8, 16
DIRS = ((-1, 0), (1, 0), (0, -1), (0, 1))

g = {
    "round": None,
    "last_tick": -1,
    "prev_tick": -1,
    "prev_tanks": {},
    "vel": {},
    "last_fire_out": False,
    "last_shot_tick": -999,
    "last_say_tick": -999,
    "last_thought_tick": -999,
    "last_thought_text": "",
    "pending_thought": "",
    "suggested_target": None,
    "suggested_until": 0,
    "mine_mem": [],
    "stuck": 0,
    "prev_pos": None,
    "prev_angle": 0.0,
    "prev_move_cmd": 0,
    "grid_sig": None,
    "grid": None,
    "gatling_commit": False,
    "last_laser_tick": -999,
    "errors": 0,
}


def clamp(v, lo, hi):
    return lo if v < lo else hi if v > hi else v


def angle_diff(a, b):
    return (a - b + 180.0) % 360.0 - 180.0


def angle_to(x, y, tx, ty):
    return math.degrees(math.atan2(tx - x, -(ty - y))) % 360.0


def grid_angle(a):
    return (round(a / 10.0) * 10.0) % 360.0


def turn_bit(cur, aim):
    d = angle_diff(aim, cur)
    if d > 5.0:
        return R
    if d < -5.0:
        return L
    return 0


def new_angle(cur, tbit):
    if tbit == L:
        return (cur - 10.0) % 360.0
    if tbit == R:
        return (cur + 10.0) % 360.0
    return cur


def build_grid(maze):
    S = float(maze.get("scale") or 64.0)
    w = int(maze.get("width") or 1)
    h = int(maze.get("height") or 1)
    raw = maze.get("walls") or []
    parsed = []
    for seg in raw:
        try:
            x1, y1, x2, y2 = float(seg[0]), float(seg[1]), float(seg[2]), float(seg[3])
        except Exception:
            continue
        parsed.append((round(x1 / S), round(y1 / S), round(x2 / S), round(y2 / S)))
    sig = (w, h, round(S, 3), tuple(parsed))
    if g["grid_sig"] == sig and g["grid"] is not None:
        return g["grid"]
    blocked = set()
    for gx1, gy1, gx2, gy2 in parsed:
        if gx1 == gx2:
            a, b = (gy1, gy2) if gy1 <= gy2 else (gy2, gy1)
            if 0 < gx1 < w:
                for r in range(a, b):
                    if 0 <= r < h:
                        blocked.add(((gx1 - 1, r), (gx1, r)))
        elif gy1 == gy2:
            a, b = (gx1, gx2) if gx1 <= gx2 else (gx2, gx1)
            if 0 < gy1 < h:
                for c in range(a, b):
                    if 0 <= c < w:
                        blocked.add(((c, gy1 - 1), (c, gy1)))
    grid = {"S": S, "w": w, "h": h, "blocked": blocked}
    g["grid_sig"] = sig
    g["grid"] = grid
    return grid


def cell_of(x, y, grid):
    S = grid["S"]
    c = clamp(int(x / S), 0, grid["w"] - 1)
    r = clamp(int(y / S), 0, grid["h"] - 1)
    return (c, r)


def bfs(grid, start, block_cells=None):
    w, h, blocked = grid["w"], grid["h"], grid["blocked"]
    dist = {start: 0}
    parent = {start: None}
    q = [start]
    head = 0
    while head < len(q):
        c, r = q[head]
        head += 1
        d = dist[(c, r)] + 1
        for dc, dr in DIRS:
            nc, nr = c + dc, r + dr
            if nc < 0 or nr < 0 or nc >= w or nr >= h:
                continue
            if (c, r) < (nc, nr):
                e = ((c, r), (nc, nr))
            else:
                e = ((nc, nr), (c, r))
            if e in blocked:
                continue
            nxt = (nc, nr)
            if block_cells and nxt in block_cells:
                continue
            if nxt not in dist:
                dist[nxt] = d
                parent[nxt] = (c, r)
                q.append(nxt)
    return dist, parent


def path_between(grid, start, goal, block_cells=None):
    dist, parent = bfs(grid, start, block_cells)
    if goal not in dist:
        return None
    path = []
    cur = goal
    while cur is not None:
        path.append(cur)
        cur = parent[cur]
    path.reverse()
    return path


def has_los(x1, y1, x2, y2, grid):
    S = grid["S"]
    dx, dy = x2 - x1, y2 - y1
    d = math.hypot(dx, dy)
    if d < 1e-6:
        return True
    steps = int(d / (S * 0.06)) + 1
    if steps > 120:
        steps = 120
    prev = cell_of(x1, y1, grid)
    for i in range(1, steps + 1):
        t = i / steps
        c = cell_of(x1 + dx * t, y1 + dy * t, grid)
        if c != prev:
            if abs(c[0] - prev[0]) + abs(c[1] - prev[1]) != 1:
                return False
            if (prev, c) in grid["blocked"] or (c, prev) in grid["blocked"]:
                return False
            prev = c
    return True


def trace_lead_dist(points, speed, preds):
    """Min distance between traced bullet (constant speed along polyline) and predicted target."""
    if not points or len(points) < 2:
        return 1e9, 0
    segs = []
    total = 0.0
    for i in range(len(points) - 1):
        x1, y1 = points[i]
        x2, y2 = points[i + 1]
        ln = math.hypot(x2 - x1, y2 - y1)
        if ln > 1e-9:
            segs.append((total, total + ln, x1, y1, (x2 - x1) / ln, (y2 - y1) / ln))
            total += ln
    if not segs:
        return 1e9, 0
    n = len(preds)
    best = 1e9
    best_t = 0
    si = 0
    max_t = min(n - 1, 110)
    for t in range(1, max_t + 1):
        d = speed * t
        if d > total:
            break
        while si < len(segs) and segs[si][1] < d:
            si += 1
        if si >= len(segs):
            break
        a, b, x1, y1, ux, uy = segs[si]
        pos = d - a
        bx = x1 + ux * pos
        by = y1 + uy * pos
        px, py = preds[t]
        dist = math.hypot(bx - px, by - py)
        if dist < best:
            best = dist
            best_t = t
    return best, best_t


def make_preds(tx, ty, vx, vy, grid, n=112):
    S = grid["S"]
    lo_x, hi_x = 0.1 * S, (grid["w"] - 0.1) * S
    lo_y, hi_y = 0.1 * S, (grid["h"] - 0.1) * S
    out = [(tx, ty)]
    for t in range(1, n):
        out.append((clamp(tx + vx * t, lo_x, hi_x), clamp(ty + vy * t, lo_y, hi_y)))
    return out


def muzzle_xy(x, y, ang, S):
    r = math.radians(ang)
    m = 0.28125 * S
    return x + math.sin(r) * m, y - math.cos(r) * m


def near_mine(x, y, S, margin=0.5):
    lim = margin * S
    for mx, my, _ in g["mine_mem"]:
        if abs(x - mx) < lim and abs(y - my) < lim:
            if math.hypot(x - mx, y - my) < lim:
                return True
    return False


def path_safe(grid, start, goal):
    """BFS path avoiding remembered mine cells; fall back to plain path."""
    S = grid["S"]
    if g["mine_mem"]:
        block = set()
        for mc, mr in ((int(m[0] / S), int(m[1] / S)) for m in g["mine_mem"]):
            for dc in (-1, 0, 1):
                for dr in (-1, 0, 1):
                    c = (mc + dc, mr + dr)
                    if 0 <= c[0] < grid["w"] and 0 <= c[1] < grid["h"]:
                        cx = (c[0] + 0.5) * S
                        cy = (c[1] + 0.5) * S
                        if near_mine(cx, cy, S, 0.62):
                            block.add(c)
        if start not in block:
            p = path_between(grid, start, goal, block_cells=block)
            if p is not None:
                return p
    return path_between(grid, start, goal)



def point_polyline_dist(px, py, pts):
    """Closest distance and closest point from (px,py) to polyline pts."""
    best = 1e9
    bx, by = px, py
    if not pts:
        return best, bx, by
    if len(pts) == 1:
        x, y = pts[0]
        return math.hypot(px - x, py - y), x, y
    for i in range(len(pts) - 1):
        x1, y1 = pts[i]
        x2, y2 = pts[i + 1]
        dx, dy = x2 - x1, y2 - y1
        l2 = dx * dx + dy * dy
        t = 0.0 if l2 < 1e-9 else clamp(((px - x1) * dx + (py - y1) * dy) / l2, 0.0, 1.0)
        qx, qy = x1 + dx * t, y1 + dy * t
        d = math.hypot(px - qx, py - qy)
        if d < best:
            best = d
            bx, by = qx, qy
    return best, bx, by


def escape_move_mask(x, y, cur, S, tvx, tvy):
    """Pick a one-tick movement mask maximizing displacement away from threat vector."""
    best = None
    for mv in (0, F, B, L, R, F | L, F | R, B | L, B | R):
        na = cur
        if (mv & L) and not (mv & R):
            na = (cur - 10.0) % 360.0
        elif (mv & R) and not (mv & L):
            na = (cur + 10.0) % 360.0
        sp = 0.0
        if (mv & F) and not (mv & B):
            sp = 0.08 * S
        elif (mv & B) and not (mv & F):
            sp = -0.05 * S
        rad = math.radians(na)
        dx = math.sin(rad) * sp
        dy = -math.cos(rad) * sp
        sc = dx * tvx + dy * tvy
        if mv == 0:
            sc -= 0.25
        nx, ny = x + dx, y + dy
        if near_mine(nx, ny, S, 0.62):
            sc -= 80.0
        else:
            # also prefer staying away from remembered mines generally
            for mx_, my_, _ in g["mine_mem"]:
                dmin = math.hypot(nx - mx_, ny - my_)
                if dmin < 1.2 * S:
                    sc -= (1.2 * S - dmin) / S * 3.0
        if best is None or sc > best[0]:
            best = (sc, mv)
    return best[1]

def remember_mines(obs, tick):
    for m in obs.get("mines") or []:
        try:
            mx, my = float(m["x"]), float(m["y"])
        except Exception:
            continue
        found = False
        for rec in g["mine_mem"]:
            if abs(rec[0] - mx) < 8.0 and abs(rec[1] - my) < 8.0:
                rec[0], rec[1] = mx, my
                found = True
                break
        if not found:
            g["mine_mem"].append([mx, my, tick])
    if len(g["mine_mem"]) > 40:
        del g["mine_mem"][: len(g["mine_mem"]) - 40]
    for ev in obs.get("events") or []:
        if ev.get("kind") == "detonated" and ev.get("weapon") == "mine":
            ex, ey = float(ev.get("x", 0)), float(ev.get("y", 0))
            g["mine_mem"] = [m for m in g["mine_mem"] if math.hypot(m[0] - ex, m[1] - ey) > 12.0]


def probe_plans(plans, watch, n_tanks):
    """plans: list of list of (move, fire_bool) action specs; build rows with our keys only."""
    return None


def build_probe_rows(macro, fire_first, hold_fire, my_idx, n_tanks, fire_row0=None):
    rows = []
    h = len(macro)
    ef = g.get("_enemy_fire") or ()
    for i, mv in enumerate(macro):
        row = [0] * n_tanks
        fkey = 0
        if hold_fire:
            fkey = FIRE
        elif i == 0 and fire_first:
            fkey = FIRE
        row[my_idx] = (mv & 0x0F) | fkey
        if i == 0 and ef:
            for idx, mask in ef:
                if idx != my_idx and 0 <= idx < n_tanks:
                    row[idx] |= mask
        rows.append(row)
    return rows


def run_probe_safety(my_id, my_idx, ally_ids, enemy_ids, desired_move, fire_key, hold_fire,
                     H, n_tanks, desired_override=None, release_fallback=False):
    """Evaluate desired + fallback macros; return chosen action (move, fire)."""
    if sim is None:
        return desired_move, fire_key
    F_, B_, L_, R_ = F, B, L, R
    macros = [
        ("stay", [0] * H),
        ("back", [B_] * H),
        ("fwd", [F_] * H),
        ("left", [L_] * H),
        ("right", [R_] * H),
        ("bl", [B_ | L_] * H),
        ("br", [B_ | R_] * H),
        ("fl", [F_ | L_] * H),
        ("fr", [F_ | R_] * H),
        ("lf", ([L_] * min(3, H) + [F_] * max(0, H - 3))),
        ("rf", ([R_] * min(3, H) + [F_] * max(0, H - 3))),
        ("l6f", ([L_] * min(6, H) + [F_] * max(0, H - 6))),
        ("r6f", ([R_] * min(6, H) + [F_] * max(0, H - 6))),
    ]
    if H > 20:
        macros = [m for m in macros if m[0] in ("stay", "back", "fwd", "left", "right", "bl", "br", "fl", "fr")]
    if desired_override is not None:
        desired_macro = desired_override
    else:
        desired_macro = [desired_move & 0x0F] * H
    plans = []
    meta = []  # (move, fire_out, is_desired, name)
    desired_fire_out = bool(fire_key) or bool(hold_fire)
    plans.append(build_probe_rows(desired_macro, bool(fire_key), hold_fire, my_idx, n_tanks))
    meta.append((desired_move, desired_fire_out, True, "desired"))
    for name, mac in macros:
        fm = mac[0] & 0x0F
        if hold_fire:
            plans.append(build_probe_rows(mac, False, True, my_idx, n_tanks))
            meta.append((fm, True, False, name))
            plans.append(build_probe_rows(mac, False, False, my_idx, n_tanks))
            meta.append((fm, False, False, name + "_rel"))
        elif fire_key:
            plans.append(build_probe_rows(mac, True, False, my_idx, n_tanks))
            meta.append((fm, True, False, name))
            if release_fallback:
                plans.append(build_probe_rows(mac, False, False, my_idx, n_tanks))
                meta.append((fm, False, False, name + "_rel"))
        else:
            plans.append(build_probe_rows(mac, False, False, my_idx, n_tanks))
            meta.append((fm, False, False, name))
    try:
        res = sim.probe(plans, watch=my_id)
    except Exception:
        return desired_move, fire_key

    tv = g.get("_threat_vec") or (0.0, 0.0)
    tx, ty = tv
    infos = []
    for r in res:
        hits = r.get("hits") or []
        safe = True
        killed_enemy = False
        for h in hits:
            v = h.get("victim")
            if v == my_id or v in ally_ids:
                safe = False
            elif v in enemy_ids:
                killed_enemy = True
        ht = r.get("hit_tick")
        survive = 999 if ht is None else int(ht)
        infos.append((safe, killed_enemy, survive))

    # desired safe & kills -> take it
    if infos[0][0] and infos[0][1]:
        return meta[0][0], meta[0][1]
    # any safe kill plan, prefer hold/desired fire semantics
    for idx in range(len(infos)):
        if infos[idx][0] and infos[idx][1]:
            if idx == 0 or meta[idx][3] == "desired":
                continue
            return meta[idx][0], meta[idx][1]
    if infos[0][0]:
        return meta[0][0], meta[0][1]
    cur_angle = g.get("_cur_angle", 0.0)
    S = g.get("_S", 100.0)
    mxx = g.get("_mx", 0.0)
    myy = g.get("_my", 0.0)
    ranked_safe = []
    ranked_all = []
    for idx in range(1, len(meta)):
        safe, kill, surv = infos[idx]
        mv, fout, _, name = meta[idx]
        na = cur_angle
        if (mv & L) and not (mv & R):
            na = (cur_angle - 10.0) % 360.0
        elif (mv & R) and not (mv & L):
            na = (cur_angle + 10.0) % 360.0
        sp = 0.0
        if (mv & F) and not (mv & B):
            sp = 0.08 * S
        elif (mv & B) and not (mv & F):
            sp = -0.05 * S
        rad = math.radians(na)
        dx = math.sin(rad) * sp
        dy = -math.cos(rad) * sp
        dscore = dx * tx + dy * ty
        if near_mine(mxx + dx, myy + dy, S, 0.5):
            dscore -= 60.0
        if mv == 0:
            dscore -= 0.5
        if safe:
            if fout:
                dscore += 0.02
            ranked_safe.append((dscore, idx))
        ranked_all.append((surv, dscore, idx))
    if ranked_safe:
        ranked_safe.sort(key=lambda r: r[0], reverse=True)
        idx = ranked_safe[0][1]
        return meta[idx][0], meta[idx][1]
    ranked_all.sort(key=lambda r: (r[0], r[1]), reverse=True)
    idx = ranked_all[0][2]
    return meta[idx][0], meta[idx][1]


def safe_plan_custom(my_id, my_idx, ally_ids, enemy_ids, our_key_rows, n_tanks):
    """Build probe plans for custom first-tick action variations.
    our_key_rows: list of list of per-tick moves (without fire). Returns list results."""
    if sim is None:
        return None
    plans = []
    for seq in our_key_rows:
        rows = []
        for mv in seq:
            row = [0] * n_tanks
            row[my_idx] = mv & 0x1F
            rows.append(row)
        plans.append(rows)
    try:
        return sim.probe(plans, watch=my_id)
    except Exception:
        return None


def hits_info(r, my_id, ally_ids, enemy_ids):
    safe = True
    enemy_kill = False
    for h in r.get("hits") or []:
        v = h.get("victim")
        if v == my_id or v in ally_ids:
            safe = False
        elif v in enemy_ids:
            enemy_kill = True
    return safe, enemy_kill


def compute_threat_vec(obs, me, S):
    tx = ty = 0.0
    mx, my = me["x"], me["y"]
    items = []
    for b in obs.get("bullets") or []:
        items.append((b.get("x"), b.get("y"), b.get("vx", 0), b.get("vy", 0), 1.0))
    for p in obs.get("projectiles") or []:
        w = 1.4 if p.get("kind") in ("frag", "gatling", "homing", "remote") else 0.8
        items.append((p.get("x"), p.get("y"), p.get("vx", 0), p.get("vy", 0), w))
    for m in obs.get("mines") or []:
        items.append((m.get("x"), m.get("y"), 0, 0, 0.8))
    for x, y, vx, vy, w in items:
        if x is None or y is None:
            continue
        dx = mx - x
        dy = my - y
        d = math.hypot(dx, dy)
        if d < 1e-6 or d > 5.0 * S:
            continue
        weight = w / (d / S + 0.35)
        if (vx * dx + vy * dy) > 0:
            weight *= 2.2
        tx += dx / d * weight
        ty += dy / d * weight
    for dr in obs.get("death_rays") or []:
        if dr.get("phase") in ("charging", "firing"):
            o = dr.get("origin") or [0, 0]
            dx = mx - o[0]
            dy = my - o[1]
            d = math.hypot(dx, dy)
            if d > 1e-6:
                tx += dx / d * 1.5
                ty += dy / d * 1.5
    return tx, ty


def handle_normal(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))
    muzzle = 0.28125 * S
    speed = 0.09 * S
    enemy_ids = {t["id"] for t in enemies}
    ally_ids = {t["id"] for t in allies}
    max_b = int(me.get("max_bullets") or 5)
    live_b = int(me.get("live_bullets") or 0)
    slot_soon = bool(g.get("slot_soon", True))
    can_shoot = not (live_b >= max_b and not slot_soon)
    reserve = live_b >= 2
    if target is None:
        return {"aim": cur, "want_fire": False, "move": 0, "thought": "待机"}
    tid = target["id"]
    tx, ty = float(target["x"]), float(target["y"])
    tvx, tvy = g["vel"].get(tid, (0.0, 0.0))
    t_speed = math.hypot(tvx, tvy)
    moving = t_speed > 0.012 * S
    dist_t = math.hypot(tx - mx, ty - my)
    los = has_los(mx, my, tx, ty, grid)
    shot_angle = None
    thought = "接敌"
    if can_shoot and sim is not None:
        if not moving:
            # target slow/rotating in place: short exact shots (direct or <=1 bounce)
            best_hit = None
            for k in range(36):
                ang = k * 10.0
                r = math.radians(ang)
                ux, uy = math.sin(r), -math.cos(r)
                try:
                    tr = sim.trace_bullet_hit(mx + ux * muzzle, my + uy * muzzle, ux * speed, uy * speed,
                                              my_id, 24 if reserve else 30, 250)
                except Exception:
                    continue
                ht = tr.get("hit_tank")
                if ht in enemy_ids:
                    ticks = int(tr.get("ticks", 0))
                    bounces = int(tr.get("bounces", 0))
                    # conservative: short travel only; no speculative long ricochets
                    tmax = 8 if reserve else 18
                    if ticks > tmax or (bounces > 0 and (reserve or ticks > 11)) or bounces > 1:
                        continue
                    turns = abs(angle_diff(ang, cur)) / 10.0
                    hs = 1 if tr.get("hit_shield") else 0
                    score = (hs, turns * 0.8 + ticks * 0.08)
                    if best_hit is None or score < best_hit[0]:
                        best_hit = (score, ang, ticks, hs)
            if best_hit is not None:
                shot_angle = best_hit[1]
                thought = "瞄准"
        elif los:
            preds = make_preds(tx, ty, tvx, tvy, grid, 60)
            best_lead = None
            aim0 = angle_to(mx, my, tx, ty)
            for _ in range(2):
                tt = math.hypot(tx + tvx * 2 - mx, ty + tvy * 2 - my) / max(speed, 1e-6)
                ax, ay = tx + tvx * tt, ty + tvy * tt
                aim0 = angle_to(mx, my, ax, ay)
            base = grid_angle(aim0)
            for delta in (-2, -1, 0, 1, 2):
                ang = (base + delta * 10.0) % 360.0
                r = math.radians(ang)
                ux, uy = math.sin(r), -math.cos(r)
                try:
                    tr = sim.trace_bullet(mx + ux * muzzle, my + uy * muzzle, ux * speed, uy * speed,
                                          my_id, 26, 250)
                except Exception:
                    continue
                ht = tr.get("hit_tank")
                if ht in ally_ids or ht == my_id:
                    continue
                d, tt = trace_lead_dist(tr.get("points") or [], speed, preds)
                if d < (0.13 * S if reserve else 0.22 * S) and tt <= (7 if reserve else 12):
                    sc = d + abs(angle_diff(ang, cur)) * 0.002 * S + tt * 0.002 * S
                    if best_lead is None or sc < best_lead[0]:
                        best_lead = (sc, ang, d, tt)
            if best_lead is not None:
                shot_angle = best_lead[1]
                thought = "试射"
    my_cell = cell_of(mx, my, grid)
    tc = cell_of(tx, ty, grid)
    path = path_safe(grid, my_cell, tc)
    if path and len(path) >= 2:
        nc = path[1]
        waypoint = ((nc[0] + 0.5) * S, (nc[1] + 0.5) * S)
        wa = angle_to(mx, my, waypoint[0], waypoint[1])
    else:
        wa = angle_to(mx, my, tx, ty)
    if shot_angle is not None:
        tbit = turn_bit(cur, shot_angle)
        na = new_angle(cur, tbit)
        if abs(angle_diff(shot_angle, na)) <= 5.0:
            # firing this tick: hold still (avoid driving into own bullet)
            return {"aim": shot_angle, "want_fire": True, "move": 0, "thought": thought}
        # still turning to aim: keep closing if heading roughly toward target/waypoint
        move = 0
        if abs(angle_diff(shot_angle, wa)) <= 35.0 and abs(angle_diff(wa, cur)) <= 30.0:
            move = F
        return {"aim": shot_angle, "want_fire": True, "move": move, "thought": thought}
    if los:
        aim0 = angle_to(mx, my, tx, ty)
        if moving:
            for _ in range(2):
                tt = math.hypot(tx + tvx * 2 - mx, ty + tvy * 2 - my) / max(speed, 1e-6)
                ax, ay = tx + tvx * tt, ty + tvy * tt
                aim0 = angle_to(mx, my, ax, ay)
        aim = grid_angle(aim0)
        if abs(angle_diff(aim, wa)) > 45.0:
            aim = grid_angle(wa)
        if dist_t < 0.9 * S:
            move = B
        elif abs(angle_diff(aim, cur)) <= 25.0 and abs(angle_diff(wa, cur)) <= 30.0:
            move = F
        else:
            move = 0
        thought = "瞄准" if dist_t < 4 * S else "接敌"
    else:
        aim = grid_angle(wa)
        move = F if abs(angle_diff(wa, cur)) <= 25.0 else 0
        thought = "找路"
    if g["stuck"] >= 2 and move == F:
        move = B
    # team spacing: avoid stacking on the same spot as a teammate
    if allies and move == F:
        near_ally = None
        for a in allies:
            da = math.hypot(float(a["x"]) - mx, float(a["y"]) - my)
            if near_ally is None or da < near_ally[0]:
                near_ally = (da, int(a.get("id", -1)))
        if near_ally is not None and near_ally[0] < 0.9 * S and my_id > near_ally[1]:
            move = 0 if near_ally[0] > 0.55 * S else B
    return {"aim": aim, "want_fire": False, "move": move, "thought": thought}


def choose_target(obs, me, my_id, enemies, allies, grid, tick):
    if not enemies:
        return None
    mx, my = float(me["x"]), float(me["y"])
    my_cell = cell_of(mx, my, grid)
    dist, _ = bfs(grid, my_cell)
    # honored teammate suggestion
    sug = g["suggested_target"]
    if sug is not None and tick <= g["suggested_until"]:
        for t in enemies:
            if t["id"] == sug:
                c = cell_of(float(t["x"]), float(t["y"]), grid)
                if c in dist and dist[c] <= min(
                        (dist.get(cell_of(float(e["x"]), float(e["y"]), grid), 99) for e in enemies)) + 3:
                    return t
                if c in dist:
                    return t
    best = None
    best_key = None
    for t in enemies:
        c = cell_of(float(t["x"]), float(t["y"]), grid)
        d = dist.get(c, 999)
        euc = math.hypot(float(t["x"]) - mx, float(t["y"]) - my) / grid["S"]
        key = (d, euc)
        if best_key is None or key < best_key:
            best_key = key
            best = t
    return best


def handle_laser(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))
    enemy_ids = {t["id"] for t in enemies}
    ally_ids = {t["id"] for t in allies}
    # currently firing?
    active = False
    for lz in obs.get("lasers") or []:
        if lz.get("owner") == my_id:
            active = True
    if active or (tick - g["last_laser_tick"] < 8):
        return {"aim": cur, "want_fire": False, "move": 0, "thought": "激光"}
    # test firing with turn options
    if sim is not None and enemies:
        H = 16
        seqs = []
        for tbit in (0, L, R):
            seq = [0] * H
            seq[0] = tbit | FIRE
            seqs.append(seq)
        res = safe_plan_custom(my_id, my_idx, ally_ids, enemy_ids, seqs, n_tanks)
        if res:
            best = None
            for i, r in enumerate(res):
                safe, kill = hits_info(r, my_id, ally_ids, enemy_ids)
                if safe and kill:
                    tbit = (0, L, R)[i]
                    # also check no ally hit? hits_info covers ally deaths
                    best = tbit
                    break
            if best is not None:
                return {"aim": None, "want_fire": False, "move": 0, "thought": "开火",
                        "explicit_turn_fire": best, "fire_now": True}
    # not firing: aim along best laser path (approx via bullet trace polyline length)
    aim = grid_angle(angle_to(mx, my, float(target["x"]), float(target["y"]))) if target else cur
    if sim is not None and target is not None:
        speed = 0.09 * S
        muzzle = 0.28125 * S
        best_sc = None
        laser_len = 560.0 * (S / 50.0)
        tx, ty = float(target["x"]), float(target["y"])
        tvx, tvy = g["vel"].get(target["id"], (0.0, 0.0))
        preds = make_preds(tx, ty, tvx, tvy, grid, 60)
        for k in range(36):
            ang = k * 10.0
            r = math.radians(ang)
            ux, uy = math.sin(r), -math.cos(r)
            try:
                tr = sim.trace_bullet(mx + ux * muzzle, my + uy * muzzle, ux * speed, uy * speed,
                                      my_id, 140, 250)
            except Exception:
                continue
            ht = tr.get("hit_tank")
            if ht in ally_ids or ht == my_id:
                continue
            pts = tr.get("points") or []
            # evaluate laser path: laser length huge, so bullet polyline up to tick ~ many; use time scaled?
            # laser speed 70 vs bullet 4.5 -> in 8 ticks covers 560 units = 560*S/50 = 11.2S
            segs_len = laser_len
            # sample along polyline points and check distance to predicted target path
            # approximate using trace polyline with distance capped at laser_len
            # build sampled points at bullet tick granularity (path geometry independent of speed)
            # target moving: compare shortest distance from polyline to target current/pred
            px, py = tx, ty
            # quick min distance from polyline to target current pos
            best_d = 1e9
            for i in range(len(pts) - 1):
                x1, y1 = pts[i]
                x2, y2 = pts[i + 1]
                ax, bx = x1, x2
                ay, by = y1, y2
                dx, dy = bx - ax, by - ay
                L2 = dx * dx + dy * dy
                tt = 0.0 if L2 < 1e-9 else clamp(((px - ax) * dx + (py - ay) * dy) / L2, 0.0, 1.0)
                qx, qy = ax + dx * tt, ay + dy * tt
                d = math.hypot(qx - px, qy - py)
                if d < best_d:
                    best_d = d
            # add predicted target positions roughly: check future pos as well at 0.1S increments limited
            for step in (0.3, 0.6, 1.0, 1.5):
                px = tx + tvx * step * 10
                py = ty + tvy * step * 10
                for i in range(len(pts) - 1):
                    x1, y1 = pts[i]
                    x2, y2 = pts[i + 1]
                    dx, dy = x2 - x1, y2 - y1
                    L2 = dx * dx + dy * dy
                    tt = 0.0 if L2 < 1e-9 else clamp(((px - x1) * dx + (py - y1) * dy) / L2, 0.0, 1.0)
                    qx, qy = x1 + dx * tt, y1 + dy * tt
                    d = math.hypot(qx - px, qy - py)
                    if d < best_d:
                        best_d = d
            turn_steps = abs(angle_diff(ang, cur)) / 10.0
            sc = best_d + turn_steps * 0.01 * S
            if best_sc is None or sc < best_sc:
                best_sc = sc
                aim = ang
    return {"aim": aim, "want_fire": False, "move": 0, "thought": "激光"}


def handle_frag(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))
    frag = me.get("my_frag")
    enemy_ids = {t["id"] for t in enemies}
    ally_ids = {t["id"] for t in allies}
    enemy_frags = [p for p in (obs.get("projectiles") or [])
                   if p.get("kind") == "frag" and p.get("owner") != my_id]
    if frag:
        fx, fy = float(frag["x"]), float(frag["y"])
        det = False
        if enemies:
            ne = min(enemies, key=lambda t: math.hypot(float(t["x"]) - fx, float(t["y"]) - fy))
            dx, dy = float(ne["x"]), float(ne["y"])
            d_en = math.hypot(dx - fx, dy - fy)
            vx, vy = g["vel"].get(ne["id"], (0, 0))
            predx, predy = dx + vx * 3, dy + vy * 3
            d_pred = math.hypot(predx - fx, predy - fy)
            d_me = math.hypot(mx - fx, my - fy)
            d_ally = min([math.hypot(float(a["x"]) - fx, float(a["y"]) - fy) for a in allies], default=1e9)
            # don't kill enemy while their live frag is close to us: it detonates on their death
            danger_frag_me = 1e9
            for ep in enemy_frags:
                danger_frag_me = min(danger_frag_me, math.hypot(float(ep["x"]) - mx, float(ep["y"]) - my))
            if ((d_pred < 0.85 * S or d_en < 0.35 * S) and d_me > 1.15 * S and d_ally > 1.15 * S
                    and danger_frag_me > 2.3 * S and not near_mine(mx, my, S, 0.7)):
                det = True
        if det and frag.get("can_detonate"):
            return {"aim": cur, "want_fire": True, "move": 0, "thought": "引爆",
                    "shoot_confirm": True}
        # stay away from enemy, enemy frags and other projectiles
        tvx = tvy = 0.0
        if enemies:
            ne = min(enemies, key=lambda t: math.hypot(float(t["x"]) - mx, float(t["y"]) - my))
            ex, ey = float(ne["x"]), float(ne["y"])
            d = math.hypot(mx - ex, my - ey)
            if d > 1e-6:
                w = 1.6 / (d / S + 0.4)
                tvx += (mx - ex) / d * w
                tvy += (my - ey) / d * w
        for p in (obs.get("projectiles") or []):
            if p.get("kind") in ("frag", "fragment", "gatling", "homing", "remote"):
                px, py = float(p["x"]), float(p["y"])
                dx, dy = mx - px, my - py
                d = math.hypot(dx, dy)
                if 1e-6 < d < 4.0 * S:
                    w = (2.0 if p.get("kind") == "frag" else 1.2) / (d / S + 0.3)
                    tvx += dx / d * w
                    tvy += dy / d * w
        for b in (obs.get("bullets") or []):
            bx, by = float(b["x"]), float(b["y"])
            dx, dy = mx - bx, my - by
            d = math.hypot(dx, dy)
            if 1e-6 < d < 3.0 * S:
                w = 1.0 / (d / S + 0.35)
                tvx += dx / d * w
                tvy += dy / d * w
        if math.hypot(tvx, tvy) > 0.05:
            mv = escape_move_mask(mx, my, cur, S, tvx, tvy)
            return {"aim": cur, "want_fire": False, "move": 0, "thought": "破片",
                    "explicit_move": mv}
        return {"aim": cur, "want_fire": False, "move": 0, "thought": "破片"}
    # no frag in flight -> try launch
    if target is not None and sim is not None:
        speed = 0.09 * S
        muzzle = 0.28125 * S
        tx, ty = float(target["x"]), float(target["y"])
        tvx, tvy = g["vel"].get(target["id"], (0.0, 0.0))
        moving = math.hypot(tvx, tvy) > 0.012 * S
        preds = make_preds(tx, ty, tvx, tvy, grid, 100)
        best = None
        base = grid_angle(cur)
        cand_deltas = (-3, -2, -1, 0, 1, 2, 3) if moving else tuple(range(-9, 10))
        for delta in cand_deltas:
            ang = (base + delta * 10.0) % 360.0
            r = math.radians(ang)
            ux, uy = math.sin(r), -math.cos(r)
            try:
                tr = sim.trace_bullet(mx + ux * muzzle, my + uy * muzzle, ux * speed, uy * speed,
                                      my_id, 90, 250)
            except Exception:
                continue
            ht = tr.get("hit_tank")
            if ht in ally_ids or ht == my_id:
                continue
            dist, tt = trace_lead_dist(tr.get("points") or [], speed, preds)
            if ht in enemy_ids:
                dist = 0.0
            if dist < 0.55 * S and tt <= 70:
                sc = dist + abs(delta) * 0.02 * S + tt * 0.002 * S
                if best is None or sc < best[0]:
                    best = (sc, ang)
        if best is not None:
            tbit = turn_bit(cur, best[1])
            na = new_angle(cur, tbit)
            if abs(angle_diff(best[1], na)) <= 5.0:
                return {"aim": best[1], "want_fire": True, "move": 0, "thought": "破片弹"}
            return {"aim": best[1], "want_fire": True, "move": 0, "thought": "破片弹"}
    if target is not None:
        tx, ty = float(target["x"]), float(target["y"])
        my_cell = cell_of(mx, my, grid)
        tc = cell_of(tx, ty, grid)
        path = path_safe(grid, my_cell, tc)
        if path and len(path) >= 2:
            nc = path[1]
            wa = angle_to(mx, my, (nc[0] + 0.5) * S, (nc[1] + 0.5) * S)
            aim = grid_angle(wa)
            move = F if abs(angle_diff(wa, cur)) <= 25.0 else 0
        else:
            aim = grid_angle(angle_to(mx, my, tx, ty))
            move = F if abs(angle_diff(aim, cur)) <= 25.0 else 0
        return {"aim": aim, "want_fire": False, "move": move, "thought": "破片弹"}
    return {"aim": cur, "want_fire": False, "move": 0, "thought": "破片弹"}


def handle_gatling(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))
    gat = me.get("gatling") or {}
    active = bool(gat.get("active"))
    shots_left = int(gat.get("shots_left") or 0)
    spinning = bool(gat.get("spinning"))
    warmup_left = int(gat.get("warmup_left") or 0)
    if g["gatling_commit"] and not enemies:
        g["gatling_commit"] = False
    if g["gatling_commit"] and not (active or warmup_left > 0 or shots_left > 0):
        # either done firing and spinning down, or initial
        if spinning and not active:
            g["gatling_commit"] = False
    aim = cur
    want_hold = False
    if target is not None:
        tx, ty = float(target["x"]), float(target["y"])
        tvx, tvy = g["vel"].get(target["id"], (0.0, 0.0))
        speed = 0.11 * S
        # iterative lead
        tt = math.hypot(tx - mx, ty - my) / max(speed, 1e-6)
        ax, ay = tx + tvx * tt, ty + tvy * tt
        aim = grid_angle(angle_to(mx, my, ax, ay))
        los = has_los(mx, my, tx, ty, grid)
        diff = abs(angle_diff(aim, cur))
        if g["gatling_commit"]:
            want_hold = True
            # stop holding when burst fully spent (no active/warmup/shots)
            if not active and warmup_left <= 0 and shots_left <= 0:
                want_hold = False
                g["gatling_commit"] = False
        else:
            if los and diff <= 25.0 and math.hypot(tx - mx, ty - my) < 8.0 * S:
                want_hold = True
                g["gatling_commit"] = True
    move = 0
    if target is not None and not g["gatling_commit"]:
        # navigate toward target
        my_cell = cell_of(mx, my, grid)
        tc = cell_of(float(target["x"]), float(target["y"]), grid)
        path = path_safe(grid, my_cell, tc)
        if path and len(path) >= 2:
            nc = path[1]
            wa = angle_to(mx, my, (nc[0] + 0.5) * S, (nc[1] + 0.5) * S)
            if abs(angle_diff(wa, cur)) <= 25.0:
                move = F
    if want_hold:
        return {"aim": aim, "want_fire": True, "move": move, "thought": "加特林",
                "hold_fire": True}
    return {"aim": aim, "want_fire": False, "move": move, "thought": "加特林"}


def handle_homing(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))
    mine = [p for p in (obs.get("projectiles") or [])
            if p.get("kind") == "homing" and p.get("owner") == my_id]
    if mine:
        # survive: keep away from our own missile and hostile threats
        tvx, tvy = compute_threat_vec(obs, me, S)
        p0 = min(mine, key=lambda p: math.hypot(float(p["x"]) - mx, float(p["y"]) - my))
        px, py = float(p0["x"]), float(p0["y"])
        dx, dy = mx - px, my - py
        d = math.hypot(dx, dy)
        if d > 1e-6:
            w = 2.2 / (d / S + 0.4)
            tvx += dx / d * w
            tvy += dy / d * w
        for mx_, my_, _ in g["mine_mem"]:
            dx2, dy2 = mx - mx_, my - my_
            d2 = math.hypot(dx2, dy2)
            if 1e-6 < d2 < 1.2 * S:
                tvx += dx2 / d2 * 3.0
                tvy += dy2 / d2 * 3.0
        if math.hypot(tvx, tvy) > 0.02:
            mv = escape_move_mask(mx, my, cur, S, tvx, tvy)
            return {"aim": None, "want_fire": False, "move": 0, "thought": "追踪",
                    "explicit_move": mv}
        return {"aim": cur, "want_fire": False, "move": 0, "thought": "追踪"}
    # no missile in flight: launch immediately (safety probe will veto if self-danger)
    return {"aim": cur, "want_fire": True, "move": 0, "thought": "追踪"}


def handle_remote(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))
    rc = me.get("my_rc_missile")
    if rc:
        # steer missile toward target
        mxp, myp = float(rc["x"]), float(rc["y"])
        mang = float(rc.get("angle", 0.0))
        if target is not None:
            tx, ty = float(target["x"]), float(target["y"])
            tvx, tvy = g["vel"].get(target["id"], (0.0, 0.0))
            # simple lead
            spd = 0.09 * S
            tt = math.hypot(tx - mxp, ty - myp) / max(spd, 1e-6)
            ax, ay = tx + tvx * tt, ty + tvy * tt
            want = angle_to(mxp, myp, ax, ay)
            diff = angle_diff(want, mang)
            key = 0
            if diff > 7.0:
                key = R
            elif diff < -7.0:
                key = L
            # avoid self-hit: if missile close and heading toward us, steer away
            away = angle_to(mxp, myp, mx, my)
            if abs(angle_diff(away, mang)) < 30.0 and math.hypot(mx - mxp, my - myp) < 3.0 * S:
                diff2 = angle_diff(away + 180.0, mang)
                key = R if diff2 > 0 else L
            return {"aim": None, "want_fire": False, "move": 0, "thought": "遥控",
                    "explicit_move": key, "remote_active": True}
        return {"aim": cur, "want_fire": False, "move": 0, "thought": "遥控"}
    if target is not None:
        aim = grid_angle(angle_to(mx, my, float(target["x"]), float(target["y"])))
        return {"aim": aim, "want_fire": True, "move": 0, "thought": "遥控"}
    return {"aim": cur, "want_fire": False, "move": 0, "thought": "遥控"}


def handle_death_ray(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))
    dr = me.get("my_death_ray")
    if dr:
        return {"aim": cur, "want_fire": False, "move": 0, "thought": "死光", "locked": True}
    # check active death rays owned by me
    for d in obs.get("death_rays") or []:
        if d.get("owner") == my_id:
            return {"aim": cur, "want_fire": False, "move": 0, "thought": "死光", "locked": True}
    if target is None:
        return {"aim": cur, "want_fire": False, "move": 0, "thought": "死光"}
    tx, ty = float(target["x"]), float(target["y"])
    direct = angle_to(mx, my, tx, ty)
    aim = grid_angle(direct)
    # test fire with turn options when roughly facing enemy
    if sim is not None and abs(angle_diff(direct, cur)) <= 45.0:
        enemy_ids = {t["id"] for t in enemies}
        ally_ids = {t["id"] for t in allies}
        H = 52
        seqs = []
        for tbit in (0, L, R):
            seq = [0] * H
            seq[0] = tbit | FIRE
            seqs.append(seq)
        res = safe_plan_custom(my_id, my_idx, ally_ids, enemy_ids, seqs, n_tanks)
        if res:
            for i, r in enumerate(res):
                safe, kill = hits_info(r, my_id, ally_ids, enemy_ids)
                if safe and kill:
                    tbit = (0, L, R)[i]
                    return {"aim": None, "want_fire": False, "move": 0, "thought": "开火",
                            "explicit_turn_fire": tbit, "fire_now": True, "dr_fire": True}
    # move toward target / aim
    aim = grid_angle(direct)
    move = 0
    my_cell = cell_of(mx, my, grid)
    tc = cell_of(tx, ty, grid)
    path = path_safe(grid, my_cell, tc)
    if path and len(path) >= 2:
        nc = path[1]
        wa = angle_to(mx, my, (nc[0] + 0.5) * S, (nc[1] + 0.5) * S)
        if abs(angle_diff(wa, cur)) <= 25.0:
            move = F
    return {"aim": aim, "want_fire": False, "move": move, "thought": "死光"}


def handle_mine(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))
    mines_left = int(me.get("mines_left") or 0)
    if target is None:
        return {"aim": cur, "want_fire": False, "move": 0, "thought": "地雷"}
    tx, ty = float(target["x"]), float(target["y"])
    my_cell = cell_of(mx, my, grid)
    tc = cell_of(tx, ty, grid)
    path = path_safe(grid, my_cell, tc)
    if path and len(path) >= 2:
        nc = path[1]
        wa = angle_to(mx, my, (nc[0] + 0.5) * S, (nc[1] + 0.5) * S)
    elif path and len(path) == 1:
        wa = angle_to(mx, my, tx, ty)
    else:
        wa = angle_to(mx, my, tx, ty)
    aim = grid_angle(wa)
    aligned = abs(angle_diff(aim, cur)) <= 15.0
    move = F if abs(angle_diff(wa, cur)) <= 25.0 else 0
    drop = False
    if mines_left > 0 and g["stuck"] == 0:
        d_ally = min([math.hypot(float(a["x"]) - mx, float(a["y"]) - my) for a in allies], default=1e9)
        if d_ally > 1.5 * S and move == F and abs(angle_diff(aim, cur)) <= 5.0:
            drop = True
    return {"aim": aim, "want_fire": drop, "move": move, "thought": "布雷" if drop else "地雷"}


def handle_el_toro(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))
    eq = me.get("equipment") or {}
    phase = eq.get("phase") if eq.get("kind") == "el_toro" else None
    if phase in ("charge", "running"):
        return {"aim": cur, "want_fire": False, "move": F, "thought": "蛮牛", "toro_active": True}
    # try trigger if enemy roughly ahead and close
    if phase == "ready" and target is not None and sim is not None:
        tx, ty = float(target["x"]), float(target["y"])
        direct = angle_to(mx, my, tx, ty)
        if abs(angle_diff(direct, cur)) <= 30.0 and math.hypot(tx - mx, ty - my) < 3.5 * S:
            enemy_ids = {t["id"] for t in enemies}
            ally_ids = {t["id"] for t in allies}
            H = 30
            seqs = []
            variants = []
            for tbit in (0, L, R):
                for cont in (0, F):
                    seq = [cont] * H
                    seq[0] = tbit | FIRE
                    seqs.append(seq)
                    variants.append(tbit)
            res = safe_plan_custom(my_id, my_idx, ally_ids, enemy_ids, seqs, n_tanks)
            if res:
                for i, r in enumerate(res):
                    safe, kill = hits_info(r, my_id, ally_ids, enemy_ids)
                    if safe and kill:
                        tbit = variants[i]
                        return {"aim": None, "want_fire": False, "move": 0, "thought": "冲锋",
                                "explicit_turn_fire": tbit, "fire_now": True, "toro_fire": True}
    # fallback normal bullet logic
    return handle_normal(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)


def choose_crate(obs, me, enemies, grid, tick):
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    weapon = me.get("weapon") or "bullet"
    equip = me.get("equipment")
    my_cell = cell_of(mx, my, grid)
    dist, _ = bfs(grid, my_cell)
    best = None
    for c in obs.get("crates") or []:
        wx, wy = float(c["x"]), float(c["y"])
        if c.get("weapon") is not None and weapon != "bullet":
            continue
        if c.get("equip") is not None and equip is not None:
            continue
        cell = cell_of(wx, wy, grid)
        d = dist.get(cell)
        if d is None:
            continue
        d_euc = math.hypot(wx - mx, wy - my) / S
        score = d + d_euc * 0.1
        if best is None or score < best[0]:
            best = (score, d, wx, wy, c)
    if best is None:
        return None
    # only detour if reasonably close
    if best[1] <= 4:
        return best
    return None


def decide(obs, raw_line, tick_start):
    tick = int(obs.get("tick", 0))
    rnd = obs.get("round", 1)
    if g["round"] != rnd:
        g["round"] = rnd
        g["prev_tanks"] = {}
        g["vel"] = {}
        g["last_fire_out"] = False
        g["last_shot_tick"] = -999
        g["mine_mem"] = []
        g["stuck"] = 0
        g["prev_pos"] = None
        g["prev_angle"] = 0.0
        g["prev_move_cmd"] = 0
        g["gatling_commit"] = False
        g["last_laser_tick"] = -999
        g["suggested_target"] = None
        g["suggested_until"] = 0
        g["pending_thought"] = ""
        g["last_thought_text"] = ""
        g["last_say_tick"] = -999

    tanks = obs.get("tanks") or []
    me_raw = obs.get("me") or {}
    my_id = int(obs.get("my_id", me_raw.get("id", 0)))
    my_idx = 0
    me_tank = None
    for i, t in enumerate(tanks):
        if int(t.get("id", -1)) == my_id:
            my_idx = i
            me_tank = t
            break
    me = dict(me_tank or {})
    me.update(me_raw)
    n_tanks = len(tanks) if tanks else 2

    # team inference
    my_team = me.get("team")
    if my_team is None and any("team" in t for t in tanks) and "team" in me_tank:
        my_team = me_tank.get("team")

    def tteam(t):
        if "team" in t:
            return t.get("team")
        return None

    if not me.get("alive"):
        g["last_fire_out"] = False
        g["pending_thought"] = "阵亡"
        return {"forward": False, "backward": False, "left": False, "right": False, "fire": False,
                "thought": "", "say": None}, tick, rnd

    # process events
    for ev in obs.get("events") or []:
        if ev.get("kind") == "weapon_fired" and ev.get("owner") == my_id:
            if ev.get("weapon") == "laser":
                g["last_laser_tick"] = tick
            g["last_shot_tick"] = tick

    # team messages
    for m in obs.get("team_msgs") or []:
        txt = m.get("text") or ""
        if txt.startswith("集火"):
            try:
                tid = int(txt[2:].strip())
                g["suggested_target"] = tid
                g["suggested_until"] = tick + 80
            except Exception:
                pass

    enemies = []
    allies = []
    for t in tanks:
        if not t.get("alive"):
            continue
        tid = int(t.get("id", -1))
        if tid == my_id:
            continue
        if my_team is not None and tteam(t) == my_team:
            allies.append(t)
        else:
            enemies.append(t)
    enemy_ids = {int(t["id"]) for t in enemies}
    ally_ids = {int(t["id"]) for t in allies}

    maze = obs.get("maze") or {}
    grid = build_grid(maze)
    S = grid["S"]
    mx, my = float(me["x"]), float(me["y"])
    cur = float(me.get("angle", 0.0))

    # stuck detection (translation or rotation wedged by walls)
    if g["prev_pos"] is not None and g["prev_tick"] == tick - 1 and g["round"] == rnd:
        moved = math.hypot(mx - g["prev_pos"][0], my - g["prev_pos"][1])
        turned = abs(angle_diff(cur, g.get("prev_angle", cur)))
        pm = g["prev_move_cmd"]
        blocked_move = bool(pm & (F | B)) and moved < 0.012 * S
        blocked_turn = bool(pm & (L | R)) and moved < 0.012 * S and turned < 4.5
        if blocked_turn or blocked_move:
            g["stuck"] += 1
        else:
            g["stuck"] = 0
    else:
        g["stuck"] = 0

    # velocities
    vel = {}
    if g["prev_tick"] == tick - 1:
        for t in tanks:
            tid = int(t.get("id", -1))
            prev = g["prev_tanks"].get(tid)
            if prev is not None:
                vx = float(t["x"]) - prev[0]
                vy = float(t["y"]) - prev[1]
                maxv = 0.085 * S
                mag = math.hypot(vx, vy)
                if mag > maxv and mag > 1e-9:
                    vx *= maxv / mag
                    vy *= maxv / mag
                vel[tid] = (vx, vy)
    g["vel"] = vel
    g["prev_tanks"] = {int(t.get("id", -1)): (float(t["x"]), float(t["y"])) for t in tanks}

    # mine memory
    remember_mines(obs, tick)

    # slot availability for normal bullets (hold-refill when a slot is about to open)
    min_own_ticks = 999
    for b in obs.get("bullets") or []:
        if b.get("owner") == my_id:
            tl = b.get("ticks_left")
            if tl is not None and int(tl) < min_own_ticks:
                min_own_ticks = int(tl)
    max_b = int(me.get("max_bullets") or 5)
    live_b = int(me.get("live_bullets") or 0)
    g["slot_soon"] = (live_b < max_b) or (min_own_ticks <= 4)

    # load sim state
    g["_enemy_fire"] = ()
    sim_ok = False
    if sim is not None:
        try:
            sim.load_obs(raw_line if isinstance(raw_line, (bytes, bytearray)) else raw_line.encode("utf-8"))
            sim_ok = True
        except Exception:
            sim_ok = False

    target = choose_target(obs, me, my_id, enemies, allies, grid, tick)
    # maybe detour to crate
    weapon = me.get("weapon") or "bullet"
    equip = me.get("equipment")
    eq_kind = equip.get("kind") if isinstance(equip, dict) else None
    plan = None
    crate_goal = None
    if weapon == "bullet" and (equip is None or eq_kind is None):
        crate_goal = choose_crate(obs, me, enemies, grid, tick)
    if crate_goal is not None and target is not None:
        # check enemy not too close
        et = cell_of(float(target["x"]), float(target["y"]), grid)
        dist, _ = bfs(grid, cell_of(mx, my, grid))
        ed = dist.get(et, 99)
        if ed >= 2:
            # temporarily navigate to crate using normal logic-like waypoint
            wx, wy = crate_goal[2], crate_goal[3]
            my_cell = cell_of(mx, my, grid)
            path = path_safe(grid, my_cell, cell_of(wx, wy, grid))
            aim = cur
            move = 0
            if path and len(path) >= 2:
                nc = path[1]
                wa = angle_to(mx, my, (nc[0] + 0.5) * S, (nc[1] + 0.5) * S)
                aim = grid_angle(wa)
                if abs(angle_diff(wa, cur)) <= 25.0:
                    move = F
            elif path and len(path) == 1:
                aim = grid_angle(angle_to(mx, my, wx, wy))
                if abs(angle_diff(aim, cur)) <= 25.0:
                    move = F
            # still allow shooting if target aligned via normal? skip for simplicity if crate near
            if crate_goal[1] <= 4:
                plan = {"aim": aim, "want_fire": False, "move": move, "thought": "拿道具"}
                target = None  # suppress combat logic this tick

    # dispatch by weapon / equipment
    if target is not None:
        # equipment el_toro may be used while weapon bullet
        if weapon == "bullet" and eq_kind == "el_toro":
            plan = handle_el_toro(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
        elif weapon == "bullet":
            plan = handle_normal(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
        elif weapon == "laser":
            plan = handle_laser(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
        elif weapon == "frag":
            plan = handle_frag(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
        elif weapon == "gatling":
            plan = handle_gatling(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
        elif weapon == "homing":
            plan = handle_homing(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
        elif weapon == "remote":
            plan = handle_remote(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
        elif weapon == "death_ray":
            plan = handle_death_ray(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
        elif weapon == "mine":
            plan = handle_mine(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
        else:
            plan = handle_normal(obs, me, my_id, my_idx, enemies, target, allies, grid, tick, n_tanks)
    elif plan is None:
        # no target: navigate to crate, or keep evading live projectiles (aftermath)
        aim = cur
        move = 0
        if (crate_goal is not None and enemies and not obs.get("bullets")
                and not obs.get("projectiles") and not obs.get("mines")):
            wx, wy = crate_goal[2], crate_goal[3]
            my_cell = cell_of(mx, my, grid)
            path = path_safe(grid, my_cell, cell_of(wx, wy, grid))
            if path and len(path) >= 2:
                nc = path[1]
                wa = angle_to(mx, my, (nc[0] + 0.5) * S, (nc[1] + 0.5) * S)
                aim = grid_angle(wa)
                if abs(angle_diff(wa, cur)) <= 25.0:
                    move = F
            plan = {"aim": aim, "want_fire": False, "move": move, "thought": "待机"}
        else:
            tvx, tvy = compute_threat_vec(obs, me, S)
            # always avoid remembered (possibly cloaked) mines
            for mx_, my_, _ in g["mine_mem"]:
                dx, dy = mx - mx_, my - my_
                d = math.hypot(dx, dy)
                if 1e-6 < d < 1.4 * S:
                    w = 4.0 / (d / S + 0.25)
                    tvx += dx / d * w
                    tvy += dy / d * w
            if math.hypot(tvx, tvy) > 0.05:
                mv = escape_move_mask(mx, my, cur, S, tvx, tvy)
                plan = {"aim": cur, "want_fire": False, "move": 0, "thought": "闪避",
                        "explicit_move": mv}
            else:
                plan = {"aim": aim, "want_fire": False, "move": move, "thought": "待机"}
    if weapon != "gatling":
        g["gatling_commit"] = False

    thought_text = plan.get("thought") or "接敌"
    explicit = plan.get("explicit_move")
    explicit_turn_fire = plan.get("explicit_turn_fire")
    fire_now_flag = bool(plan.get("fire_now"))
    remote_active = bool(plan.get("remote_active"))
    locked = bool(plan.get("locked"))
    hold_fire = bool(plan.get("hold_fire"))
    mine_drop = bool(plan.get("mine_drop"))

    # build desired keys
    fire_key = False
    want_fire = bool(plan.get("want_fire"))
    trigger_latched = bool(me.get("trigger_latched"))
    if explicit is not None:
        desired_move = int(explicit) & 0x1F
        fire_key = (desired_move & FIRE) != 0
        desired_move &= 0x0F
    elif explicit_turn_fire is not None:
        desired_move = int(explicit_turn_fire) & 0x0F
        fire_key = True
    elif locked:
        desired_move = 0
        fire_key = False
    else:
        aim = plan.get("aim")
        tbit = 0
        na = cur
        if aim is not None:
            tbit = turn_bit(cur, float(aim))
            na = new_angle(cur, tbit)
        desired_move = (int(plan.get("move") or 0) & (F | B)) | tbit
        if want_fire:
            if hold_fire:
                fire_key = True
            elif not trigger_latched:
                # only fire once the post-turn facing actually matches the chosen aim angle
                if aim is None or abs(angle_diff(float(aim), na)) <= 5.0:
                    fire_key = True

    # generic unstuck: if wedged against wall, back off even from turn-only aim commands
    if g["stuck"] >= 2 and explicit is None and explicit_turn_fire is None and not locked and not remote_active:
        if g["stuck"] >= 5:
            desired_move = B | (L if ((tick // 3) % 2 == 0) else R)
        else:
            desired_move = B
        fire_key = False
    # avoid stepping onto remembered (cloaked) mines with desired action
    if desired_move and explicit_turn_fire is None and not locked:
        na2 = cur
        if (desired_move & L) and not (desired_move & R):
            na2 = (cur - 10.0) % 360.0
        elif (desired_move & R) and not (desired_move & L):
            na2 = (cur + 10.0) % 360.0
        sp2 = 0.0
        if (desired_move & F) and not (desired_move & B):
            sp2 = 0.08 * S
        elif (desired_move & B) and not (desired_move & F):
            sp2 = -0.05 * S
        rr = math.radians(na2)
        nx2 = mx + math.sin(rr) * sp2
        ny2 = my - math.cos(rr) * sp2
        if near_mine(nx2, ny2, S, 0.58):
            tmx = tmy = 0.0
            for mx_, my_, _ in g["mine_mem"]:
                dx, dy = mx - mx_, my - my_
                d = math.hypot(dx, dy)
                if 1e-6 < d < 1.5 * S:
                    tmx += dx / d
                    tmy += dy / d
            if math.hypot(tmx, tmy) > 1e-6:
                desired_move = escape_move_mask(mx, my, cur, S, tmx, tmy)
                fire_key = False

    # proactive laser aimer threat dodge
    laser_dodged = False
    if sim_ok and not remote_active and explicit_turn_fire is None and not plan.get("shoot_confirm"):
        aimer_map = {}
        for a in obs.get("aimers") or []:
            try:
                aimer_map[int(a.get("owner"))] = a.get("points") or []
            except Exception:
                pass
        danger_lasers = []
        for e in enemies:
            if (e.get("weapon") == "laser") and (int(e["id"]) in aimer_map):
                pts = aimer_map[int(e["id"])]
                if len(pts) >= 2:
                    d, qx, qy = point_polyline_dist(mx, my, pts)
                    if d < 1.7 * S:
                        danger_lasers.append((int(e["id"]), pts, d, qx, qy))
        if danger_lasers:
            eid, pts, dlin, qx, qy = danger_lasers[0]
            eidx = None
            for i, t in enumerate(tanks):
                if int(t.get("id", -1)) == eid:
                    eidx = i
                    break
            if eidx is not None:
                H = 12
                our_moves = [desired_move & 0x0F]
                base_moves = [0, F, B, L, R, F | L, F | R, B | L, B | R]
                for bm in base_moves:
                    if bm not in our_moves:
                        our_moves.append(bm)
                enemy_acts = [FIRE, FIRE | L, FIRE | R]
                plans = []
                for om in our_moves:
                    for ea in enemy_acts:
                        rows = []
                        for ti in range(H):
                            row = [0] * n_tanks
                            row[my_idx] = (om if ti == 0 else om)  # constant macro, no fire
                            row[eidx] = ea if ti == 0 else 0
                            rows.append(row)
                        plans.append(rows)
                try:
                    res = sim.probe(plans, watch=my_id)
                except Exception:
                    res = None
                if res:
                    nv = len(enemy_acts)
                    # rank our moves by moving away from laser line / enemy
                    tvx = mx - qx
                    tvy = my - qy
                    nrm = math.hypot(tvx, tvy)
                    if nrm > 1e-6:
                        tvx /= nrm
                        tvy /= nrm
                    else:
                        tvx, tvy = 1.0, 0.0
                    eobj = next((t for t in enemies if int(t["id"]) == eid), None)
                    if eobj is not None:
                        ex, ey = float(eobj["x"]), float(eobj["y"])
                        ee = math.hypot(mx - ex, my - ey) + 1e-6
                        tvx += (mx - ex) / ee * 0.3
                        tvy += (my - ey) / ee * 0.3
                    best_safe = None
                    best_surv = None
                    desired_all_safe = False
                    for mi, om in enumerate(our_moves):
                        all_safe = True
                        min_surv = 99
                        for vi in range(nv):
                            r = res[mi * nv + vi]
                            safe, _kill = hits_info(r, my_id, ally_ids, enemy_ids)
                            if not safe:
                                all_safe = False
                            ht = r.get("hit_tick")
                            surv = 99 if ht is None else int(ht)
                            if surv < min_surv:
                                min_surv = surv
                        na = cur
                        if (om & L) and not (om & R):
                            na = (cur - 10.0) % 360.0
                        elif (om & R) and not (om & L):
                            na = (cur + 10.0) % 360.0
                        sp = 0.0
                        if (om & F) and not (om & B):
                            sp = 0.08 * S
                        elif (om & B) and not (om & F):
                            sp = -0.05 * S
                        rad = math.radians(na)
                        disp_x = math.sin(rad) * sp
                        disp_y = -math.cos(rad) * sp
                        rank = disp_x * tvx + disp_y * tvy
                        # small bonus for movement/holding ground away from walls
                        if om != 0:
                            rank += 0.08
                        if near_mine(mx + disp_x, my + disp_y, S, 0.5):
                            rank -= 20.0
                        if all_safe:
                            if mi == 0:
                                desired_all_safe = True
                            if best_safe is None or rank > best_safe[0]:
                                best_safe = (rank, om)
                        if best_surv is None or min_surv > best_surv[0] or (
                                min_surv == best_surv[0] and rank > best_surv[2]):
                            best_surv = (min_surv, om, rank)
                    if desired_all_safe and dlin >= 0.55 * S:
                        chosen = our_moves[0]
                    else:
                        chosen = best_safe[1] if best_safe is not None else best_surv[1]
                    if chosen != our_moves[0]:
                        desired_move = chosen
                        fire_key = False
                    thought_text = "避光"
                    laser_dodged = True

    # safety probe
    if (not laser_dodged) and sim_ok and not remote_active and explicit_turn_fire is None and not plan.get("shoot_confirm"):
        # determine horizon
        long_threat = False
        for dr in obs.get("death_rays") or []:
            long_threat = True
        if obs.get("lasers"):
            long_threat = True
        for p in obs.get("projectiles") or []:
            if p.get("kind") in ("homing", "remote", "frag", "gatling"):
                long_threat = True
        any_threat = long_threat or bool(obs.get("bullets")) or bool(obs.get("projectiles")) or bool(obs.get("mines"))
        if weapon == "homing":
            H = 56
        elif weapon == "remote":
            H = 40
        else:
            H = 34 if long_threat else (18 if any_threat else 11)
        g["_threat_vec"] = compute_threat_vec(obs, me, S)
        g["_cur_angle"] = cur
        g["_S"] = S
        g["_mx"] = mx
        g["_my"] = my
        # anticipate aimed enemy shots (helps multi-enemy and duels)
        enf = []
        enemy_by_id = {int(t.get("id", -1)): t for t in enemies}
        for i, t in enumerate(tanks):
            tid = int(t.get("id", -1))
            if tid not in enemy_by_id or not t.get("alive"):
                continue
            ew = t.get("weapon") or "bullet"
            if ew not in ("bullet", "laser", "frag", "homing"):
                continue
            ex, ey = float(t["x"]), float(t["y"])
            eang = float(t.get("angle", 0.0))
            to_me = angle_to(ex, ey, mx, my)
            if abs(angle_diff(to_me, eang)) <= 14.0:
                if ew == "laser":
                    pass
                elif not has_los(ex, ey, mx, my, grid):
                    continue
                enf.append((i, FIRE))
            if len(enf) >= 2:
                break
        g["_enemy_fire"] = enf
        rel_fb = hold_fire or (weapon in ("homing", "frag", "death_ray", "laser"))
        chosen_move, chosen_fire = run_probe_safety(
            my_id, my_idx, ally_ids, enemy_ids, desired_move, fire_key, hold_fire, H, n_tanks,
            release_fallback=rel_fb)
        if hold_fire and not chosen_fire:
            g["gatling_commit"] = False
        if chosen_move != desired_move or bool(chosen_fire) != fire_key:
            # fallback macro fired? if fallback uses fire on row0
            fire_key = bool(chosen_fire)
            desired_move = chosen_move
            if desired_move != 0 or fire_key:
                thought_text = "躲弹" if not any_threat else "闪避"
    elif remote_active and sim_ok:
        # probe steering candidate plans
        H = 14
        seqs = []
        opts = [desired_move, L, R, 0]
        for opt in opts:
            seq = [opt & 0x0F] * H
            seqs.append(seq)
        res = safe_plan_custom(my_id, my_idx, ally_ids, enemy_ids, seqs, n_tanks)
        if res:
            infos = [hits_info(r, my_id, ally_ids, enemy_ids) for r in res]
            if not infos[0][0]:
                for i in range(1, len(opts)):
                    if infos[i][0]:
                        desired_move = opts[i]
                        break
            # if a steering kills enemy, prefer safe kill
            for i in range(len(opts)):
                if infos[i][0] and infos[i][1]:
                    desired_move = opts[i]
                    break
            fire_key = False
    elif plan.get("shoot_confirm"):
        # frag detonation: verify safety via probe (if possible)
        desired_move = 0
        fire_key = bool(want_fire) and not trigger_latched
        if sim_ok and fire_key:
            H = 22
            seqs = [[FIRE] + [0] * (H - 1)]
            res = safe_plan_custom(my_id, my_idx, ally_ids, enemy_ids, seqs, n_tanks)
            if res:
                safe, kill = hits_info(res[0], my_id, ally_ids, enemy_ids)
                if not safe:
                    fire_key = False
    elif explicit_turn_fire is not None:
        pass

    # final latch guard for single-press weapons
    if explicit_turn_fire is not None and trigger_latched:
        fire_key = False
        desired_move = int(explicit_turn_fire) & 0x0F
    if fire_key and not hold_fire and trigger_latched and explicit_turn_fire is None and not plan.get("shoot_confirm"):
        fire_key = False
    if fire_key and hold_fire and trigger_latched:
        # holding is fine for gatling; for others hold_fire only gatling
        pass

    # convert to keys
    act = {
        "forward": bool(desired_move & F),
        "backward": bool(desired_move & B),
        "left": bool(desired_move & L),
        "right": bool(desired_move & R),
        "fire": bool(fire_key),
    }
    # update state
    g["prev_pos"] = (mx, my)
    g["prev_angle"] = cur
    g["prev_move_cmd"] = desired_move
    g["prev_tick"] = tick
    g["last_fire_out"] = bool(fire_key)
    if fire_key:
        g["last_shot_tick"] = tick

    # thought / say handling
    g["pending_thought"] = thought_text
    # target coordination say
    say_text = None
    if my_team is not None and tick - g["last_say_tick"] >= 8:
        msg = None
        if target is not None and g["suggested_target"] != target["id"] and tick > 10:
            msg = f"集火{target['id']}"
        elif weapon == "death_ray" and plan.get("thought") == "开火":
            msg = "我开死光"
        elif weapon == "mine" and mine_drop:
            msg = "布雷小心"
        elif weapon in ("homing", "remote"):
            msg = "导弹"
        elif allies and tick < 3:
            msg = "开局"
        if msg is not None:
            say_text = msg
            g["last_say_tick"] = tick
            if msg.startswith("集火"):
                g["suggested_target"] = target["id"]
                g["suggested_until"] = tick + 80

    # thought rate limit: <= every 5 ticks, keep alive every ~40 ticks
    thought_out = ""
    lt = g["last_thought_tick"]
    if g["pending_thought"] and (tick - lt >= 5):
        thought_out = g["pending_thought"][:8]
        g["last_thought_tick"] = tick
        g["last_thought_text"] = thought_out

    out = {"round": obs.get("round"), "tick": obs.get("tick")}
    out.update(act)
    if thought_out:
        out["thought"] = thought_out
    if say_text:
        out["say"] = say_text
    return out, tick, rnd


def main():
    for line in sys.stdin:
        if not line.strip():
            continue
        t0 = time.perf_counter()
        obs = None
        try:
            obs = json.loads(line)
        except Exception:
            continue
        if obs.get("type") == "end":
            break
        if obs.get("type") != "tick":
            continue
        tick = obs.get("tick", 0)
        rnd = obs.get("round", 1)
        try:
            out, _, _ = decide(obs, line, t0)
        except Exception as exc:
            g["errors"] += 1
            if g["errors"] <= 3:
                try:
                    import traceback
                    sys.stderr.write(f"bot error tick {tick}: {exc!r}\n")
                    sys.stderr.write(traceback.format_exc())
                    sys.stderr.flush()
                except Exception:
                    pass
            out = {"round": rnd, "tick": tick, "forward": False, "backward": False,
                   "left": False, "right": False, "fire": False}
        try:
            sys.stdout.write(json.dumps(out, ensure_ascii=False) + "\n")
            sys.stdout.flush()
        except Exception:
            break


if __name__ == "__main__":
    main()
