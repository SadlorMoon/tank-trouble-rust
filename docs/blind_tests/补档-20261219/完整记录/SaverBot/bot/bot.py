#!/usr/bin/env python3
"""SaverBot: probe-MPC dodging + ballistic scan shooting + BFS navigation.
Black-box SDK only: uses bundled sim_client (libtank_sim.so) for physics lookahead.
"""
import json, math, sys, time
from pathlib import Path
from collections import deque

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here))
try:
    from sim_client import SimClient
    sim = SimClient()
    sim.rules()
except Exception:
    sim = None

F, B, L, R, FIRE = 1, 2, 4, 8, 16

def angdiff(a, b):
    return (a - b + 180.0) % 360.0 - 180.0

def dirvec(deg):
    r = math.radians(deg)
    return math.sin(r), -math.cos(r)

# ---------- maze graph cache ----------
_maze_cache = {}
def maze_graph(maze):
    w = int(maze.get("width", 0)); h = int(maze.get("height", 0))
    S = float(maze.get("scale", 64.0))
    walls = maze.get("walls") or []
    key = (w, h, round(S, 3), tuple(tuple(round(float(v), 1) for v in seg) for seg in walls))
    if key in _maze_cache:
        return _maze_cache[key]
    blocked = set()  # ((x,y),(x2,y2)) normalized edge between cells
    for seg in walls:
        x1, y1, x2, y2 = [float(v) for v in seg]
        if abs(y1 - y2) < 1.0:  # horizontal wall at grid row k
            k = int(round(y1 / S))
            a, b = sorted((x1, x2))
            for cx in range(int(math.floor(a / S + 1e-6)), int(math.ceil(b / S - 1e-6))):
                if 0 <= cx < w and 0 < k < h:
                    blocked.add(((cx, k - 1), (cx, k)))
        elif abs(x1 - x2) < 1.0:
            k = int(round(x1 / S))
            a, b = sorted((y1, y2))
            for cy in range(int(math.floor(a / S + 1e-6)), int(math.ceil(b / S - 1e-6))):
                if 0 <= cy < h and 0 < k < w:
                    blocked.add(((k - 1, cy), (k, cy)))
    adj = {}
    for cy in range(h):
        for cx in range(w):
            ns = []
            for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                nx, ny = cx + dx, cy + dy
                if 0 <= nx < w and 0 <= ny < h:
                    e = tuple(sorted(((cx, cy), (nx, ny))))
                    if e not in blocked:
                        ns.append((nx, ny))
            adj[(cx, cy)] = ns
    g = (w, h, S, adj, blocked, key)
    if len(_maze_cache) > 8:
        _maze_cache.clear()
    _maze_cache[key] = g
    return g

_bfs_cache = {}
def bfs_cached(mkey, adj, src):
    k = (mkey, src)
    if k not in _bfs_cache:
        if len(_bfs_cache) > 400:
            _bfs_cache.clear()
        _bfs_cache[k] = bfs(adj, src)
    return _bfs_cache[k]

def bfs(adj, src, maxd=12):
    dist = {src: 0}
    dq = deque([src])
    while dq:
        c = dq.popleft()
        if dist[c] >= maxd:
            continue
        for n in adj.get(c, ()):
            if n not in dist:
                dist[n] = dist[c] + 1
                dq.append(n)
    return dist

def cell_of(x, y, S, w, h):
    return (min(w - 1, max(0, int(x // S))), min(h - 1, max(0, int(y // S))))

def los_clear(x1, y1, x2, y2, S, blocked, w, h):
    """Grid raycast: sample along segment, check cell-edge crossings."""
    d = math.hypot(x2 - x1, y2 - y1)
    steps = max(1, int(d / (S * 0.08)))
    prev = cell_of(x1, y1, S, w, h)
    for i in range(1, steps + 1):
        t = i / steps
        c = cell_of(x1 + (x2 - x1) * t, y1 + (y2 - y1) * t, S, w, h)
        if c != prev:
            if abs(c[0] - prev[0]) + abs(c[1] - prev[1]) == 1:
                if tuple(sorted((prev, c))) in blocked:
                    return False
            else:
                # diagonal jump: check both L paths
                mid1 = (c[0], prev[1]); mid2 = (prev[0], c[1])
                ok1 = tuple(sorted((prev, mid1))) not in blocked and tuple(sorted((mid1, c))) not in blocked
                ok2 = tuple(sorted((prev, mid2))) not in blocked and tuple(sorted((mid2, c))) not in blocked
                if not (ok1 or ok2):
                    return False
            prev = c
    return True

# ---------- persistent state ----------
prev_pos = {}       # id -> (x,y,tick,round)
vel = {}            # id -> (vx,vy) per tick
remembered_mines = []  # (x,y,owner,round) incl. cloaked own/enemy seen earlier
prev_fire = False
last_say_tick = -100
cur_round = None
shot_cooldown_until = -1
cached_shot = None
cached_shot_tick = -10

def plan_set(H=20):
    plans = []
    # turn k ticks then move m
    for turn_key, k in ((0, 0), (L, 1), (R, 1), (L, 2), (R, 2), (L, 3), (R, 3), (L, 4), (R, 4), (L, 6), (R, 6), (L, 9), (R, 9)):
        for m in (F, B, 0):
            plans.append([turn_key] * k + [m] * (H - k))
    # move then stop / reverse
    for m, k in ((F, 4), (F, 7), (F, 11), (B, 4), (B, 7)):
        plans.append([m] * k + [0] * (H - k))
    # move, turn, move
    for tk in (L, R):
        plans.append([F] * 5 + [tk | F] * 3 + [F] * (H - 8))
        plans.append([F] * 3 + [tk] * 3 + [F] * (H - 6))
        plans.append([B] * 4 + [tk] * 3 + [F] * (H - 7))
    # continuous turn+move (arc)
    for tk in (L, R):
        plans.append([tk | F] * 4 + [F] * (H - 4))
        plans.append([tk | B] * 4 + [B] * (H - 4))
    # stay
    plans.append([0] * H)
    return plans

PLANS = plan_set(20)
H = 20
def _plan_kin(plan):
    # local frame: x=right, y=forward, distances in units of S
    a = 0.0; x = 0.0; y = 0.0; cums = [0.0]; mv = 0
    for k in plan:
        if k & L: a -= 10.0
        if k & R: a += 10.0
        cums.append(a)
        d = 0.0
        if k & F: d += 0.08; mv += 1
        if k & B: d -= 0.05; mv += 1
        if d:
            r = math.radians(a); x += math.sin(r) * d; y += math.cos(r) * d
    return (x, y, a, tuple(sorted(set(cums))), mv)
PLAN_KIN = [_plan_kin(p) for p in PLANS]
PROBE_IDX = [0,1,3,4,6,7,9,10,12,13,15,16,18,19,50,52,54]
_probe_raw_cache = {}
def probe_raw_for(stride, my_idx, idxs, hh):
    key = (stride, my_idx, len(idxs), hh)
    if key not in _probe_raw_cache:
        raw = bytearray()
        for i in idxs:
            for k in PLANS[i][:hh]:
                row = bytearray(stride); row[my_idx] = k; raw += row
        _probe_raw_cache[key] = bytes(raw)
    return _probe_raw_cache[key]

def approx_end(x, y, ang, plan, S):
    """Kinematic approx ignoring walls (for value scoring only)."""
    fwd = 0.08 * S; rev = 0.05 * S
    for k in plan:
        if k & L: ang -= 10.0
        if k & R: ang += 10.0
        dx, dy = dirvec(ang)
        if k & F: x += dx * fwd; y += dy * fwd
        if k & B: x -= dx * rev; y -= dy * rev
    return x, y, ang % 360.0

def main():
    global prev_fire, last_say_tick, cur_round, shot_cooldown_until, cached_shot, cached_shot_tick
    out_f = sys.stdout
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            obs = json.loads(line)
        except Exception:
            continue
        if obs.get("type") == "end":
            break
        if obs.get("type") != "tick":
            continue
        t_start = time.perf_counter()
        tick = int(obs.get("tick", 0)); rnd = obs.get("round")
        my_id = int(obs.get("my_id", 0))
        tanks = obs.get("tanks") or []
        me_t = next((t for t in tanks if int(t.get("id", -1)) == my_id), None)
        me = {**(me_t or {}), **(obs.get("me") or {})}
        my_team = me.get("team")
        out = {"round": rnd, "tick": tick, "forward": False, "backward": False,
               "left": False, "right": False, "fire": False, "thought": ""}
        if rnd != cur_round:
            cur_round = rnd
            prev_pos.clear(); vel.clear(); remembered_mines.clear()
            prev_fire = False; shot_cooldown_until = -1
        # velocities
        for t in tanks:
            tid = int(t.get("id", -1))
            if tid in prev_pos and prev_pos[tid][2] == tick - 1:
                vx = t["x"] - prev_pos[tid][0]; vy = t["y"] - prev_pos[tid][1]
                ov = vel.get(tid, (vx, vy))
                vel[tid] = (0.6 * vx + 0.4 * ov[0], 0.6 * vy + 0.4 * ov[1])
            prev_pos[tid] = (t["x"], t["y"], tick)
        if not me.get("alive"):
            prev_fire = False
            out_f.write(json.dumps(out) + "\n"); out_f.flush()
            continue
        mx, my, mang = float(me["x"]), float(me["y"]), float(me["angle"])
        weapon = me.get("weapon") or "bullet"
        equip = me.get("equipment") or {}
        equip_kind = equip.get("kind") if isinstance(equip, dict) else None
        phase = obs.get("phase", "playing")
        enemies = [t for t in tanks if t.get("alive") and int(t["id"]) != my_id
                   and (my_team is None or t.get("team") != my_team)]
        teammates = [t for t in tanks if t.get("alive") and int(t["id"]) != my_id
                     and my_team is not None and t.get("team") == my_team]
        maze = obs.get("maze") or {}
        w, h, S, adj, blocked, maze_key = maze_graph(maze)
        my_cell = cell_of(mx, my, S, w, h)
        dist_me = bfs_cached(maze_key, adj, my_cell)
        # remember mines (visible now; keep after cloak)
        for mn in obs.get("mines") or []:
            if mn.get("settled"):
                key = (round(mn["x"] / 4), round(mn["y"] / 4))
                if all((round(a / 4), round(b / 4)) != key for a, b, _ in remembered_mines):
                    remembered_mines.append((float(mn["x"]), float(mn["y"]), mn.get("owner")))
        if sim is not None:
            try:
                sim.load_obs(line)
            except Exception:
                pass
        # nearest enemy by BFS
        def bfs_dist_to(t):
            return dist_me.get(cell_of(t["x"], t["y"], S, w, h), 99)
        enemies.sort(key=bfs_dist_to)
        target = enemies[0] if enemies else None

        # ---------- shooting scan ----------
        best_shot = None  # (score, heading, ticks)
        cur_shot_ok = False
        want_fire = False
        thought = "巡逻"
        speed = 0.09 * S
        muzzle = 0.28125 * S
        if sim is not None and target is not None and phase != "aftermath" and cached_shot is not None and tick - cached_shot_tick < 3:
            best_shot = cached_shot
        elif sim is not None and target is not None and phase != "aftermath":
            if weapon in ("bullet", "laser", "frag", "homing", "death_ray") and equip_kind != "el_toro":
                max_t = 80 if weapon == "bullet" else 40
                enemy_ids = {int(e["id"]) for e in enemies}
                team_ids0 = {int(t["id"]) for t in teammates}
                cand = []
                for hd in list(range(0, 360, 10)) + [mang % 360.0]:
                    dx, dy = dirvec(hd)
                    try:
                        th = sim.trace_bullet_hit(mx + dx * muzzle, my + dy * muzzle,
                                                  dx * speed, dy * speed, owner=my_id, max_ticks=max_t)
                    except Exception:
                        continue
                    ht = th.get("hit_tank")
                    if ht == my_id and (th.get("ticks") or 99) <= 8:
                        continue
                    if ht in team_ids0 and (th.get("ticks") or 99) <= 40:
                        continue
                    pri = 0
                    if ht in enemy_ids: pri = 3
                    elif ht is None: pri = 2
                    elif ht == my_id: pri = 1
                    # proximity to enemy bearing
                    bear = min(abs(angdiff(hd, math.degrees(math.atan2(e["x"]-mx, -(e["y"]-my))) % 360.0)) for e in enemies)
                    if bear <= 20.0: pri = max(pri, 2)
                    cand.append((-pri, bear, hd))
                cand.sort()
                for _pri, _bear, hd in cand[:4]:
                    dx, dy = dirvec(hd)
                    try:
                        tr = sim.trace_bullet(mx + dx * muzzle, my + dy * muzzle,
                                              dx * speed, dy * speed, owner=my_id, max_ticks=max_t)
                    except Exception:
                        continue
                    pts = tr.get("points") or []
                    if len(pts) < 2:
                        continue
                    # walk polyline per tick
                    hit_tank = tr.get("hit_tank")
                    # build cumulative lengths
                    segs = []
                    total = 0.0
                    for i in range(len(pts) - 1):
                        ln = math.hypot(pts[i + 1][0] - pts[i][0], pts[i + 1][1] - pts[i][1])
                        segs.append((total, ln, pts[i], pts[i + 1]))
                        total += ln
                    kmax_all = int(min(max_t, total / speed)) if speed else 0
                    bpos = [None] * (kmax_all + 1)
                    si = 0
                    for k in range(1, kmax_all + 1):
                        dist = speed * k
                        while si < len(segs) - 1 and dist > segs[si][0] + segs[si][1]:
                            si += 1
                        cum, ln, p0, q0 = segs[si]
                        t = (dist - cum) / ln if ln > 0 else 0.0
                        t = min(max(t, 0.0), 1.0)
                        bpos[k] = (p0[0] + (q0[0] - p0[0]) * t, p0[1] + (q0[1] - p0[1]) * t)
                    # danger: static self/teammate hit soon
                    self_hit_t = tr.get("ticks") if hit_tank == my_id else None
                    team_ids = {int(t["id"]) for t in teammates}
                    team_hit_t = tr.get("ticks") if hit_tank in team_ids else None
                    if self_hit_t is not None and self_hit_t <= 8:
                        continue
                    if team_hit_t is not None and team_hit_t <= 40:
                        continue
                    for e in enemies:
                        evx, evy = vel.get(int(e["id"]), (0.0, 0.0))
                        espeed = math.hypot(evx, evy)
                        best_d = 1e9; best_k = None
                        for k in range(1, kmax_all + 1):
                            bx, by = bpos[k]
                            # predicted enemy pos, velocity decays
                            decay = min(k, 14)
                            ex = e["x"] + evx * decay; ey = e["y"] + evy * decay
                            d = math.hypot(bx - ex, by - ey)
                            if d < best_d:
                                best_d = d; best_k = k
                        R_hit = 0.24 * S
                        if best_k is not None and best_d < R_hit:
                            score = 100.0 - best_k * 1.1 - best_d / S * 30.0
                            if hit_tank == int(e["id"]):
                                score += 25.0
                            if tr.get("bounces", 0):
                                score -= tr["bounces"] * 4.0
                            if espeed > 0.05 * S:
                                score -= best_k * 0.35  # moving target uncertainty
                            if self_hit_t is not None:
                                score -= max(0.0, 30.0 - self_hit_t)
                            if weapon == "laser" and best_k * speed > 7.0 * S:
                                score -= 20.0
                            if best_shot is None or score > best_shot[0]:
                                best_shot = (score, float(hd), best_k)
                    if (time.perf_counter() - t_start) > 0.012:
                        break
        if best_shot is not None and tick - cached_shot_tick >= 3:
            cached_shot = best_shot; cached_shot_tick = tick
        # decide fire now (current heading)
        if best_shot and abs(angdiff(best_shot[1], mang)) <= 3.0 and best_shot[0] > 26.0:
            cur_shot_ok = True
        if weapon == "bullet" and equip_kind != "el_toro":
            if cur_shot_ok and not me.get("trigger_latched") and int(me.get("live_bullets", 0)) < int(me.get("max_bullets", 5)):
                want_fire = True; thought = "开火"
        elif weapon == "laser":
            if cur_shot_ok and best_shot[0] > 34.0:
                want_fire = True; thought = "激光"
        elif weapon == "frag":
            frag = me.get("my_frag")
            if frag:
                # detonate when near enemy, far from self/teammates
                near_e = min((math.hypot(frag["x"] - e["x"], frag["y"] - e["y"]) for e in enemies), default=1e9)
                near_self = math.hypot(frag["x"] - mx, frag["y"] - my)
                near_team = min((math.hypot(frag["x"] - t["x"], frag["y"] - t["y"]) for t in teammates), default=1e9)
                if near_e < 0.85 * S and near_self > 1.15 * S and near_team > 1.15 * S and not prev_fire:
                    want_fire = True; thought = "引爆"
            elif cur_shot_ok and best_shot[0] > 30.0:
                want_fire = True; thought = "破片"
        elif weapon == "homing":
            if target is not None and cur_shot_ok and bfs_dist_to(target) >= 3:
                want_fire = True; thought = "追踪"
        elif weapon == "death_ray":
            if target is not None:
                gd = math.degrees(math.atan2(target["x"] - mx, -(target["y"] - my))) % 360.0
                if abs(angdiff(gd, mang)) < 15.0 and 3 <= bfs_dist_to(target) <= 8:
                    want_fire = True; thought = "死光"
        elif weapon == "gatling":
            if target is not None:
                gd = math.degrees(math.atan2(target["x"] - mx, -(target["y"] - my))) % 360.0
                if abs(angdiff(gd, mang)) < 18.0 and los_clear(mx, my, target["x"], target["y"], S, blocked, w, h):
                    want_fire = True; thought = "加特林"
        elif weapon == "mine":
            if target is not None and int(me.get("mines_left", 0)) > 0 and not prev_fire:
                d_e = math.hypot(target["x"] - mx, target["y"] - my)
                # drop when enemy close behind/side and we are moving away, or at chokepoint
                gd = math.degrees(math.atan2(target["x"] - mx, -(target["y"] - my))) % 360.0
                behind = abs(angdiff(gd, mang)) > 110.0
                if (behind and d_e < 2.2 * S) or (len(adj.get(my_cell, ())) <= 2 and d_e < 3.0 * S and tick % 30 == 0):
                    want_fire = True; thought = "布雷"
        if equip_kind == "el_toro" and weapon == "bullet":
            want_fire = False
            if target is not None:
                gd = math.degrees(math.atan2(target["x"] - mx, -(target["y"] - my))) % 360.0
                if abs(angdiff(gd, mang)) < 12.0 and math.hypot(target["x"] - mx, target["y"] - my) < 3.0 * S \
                        and los_clear(mx, my, target["x"], target["y"], S, blocked, w, h):
                    want_fire = True; thought = "蛮牛冲锋"
        # remote missile steering overrides movement
        rc = me.get("my_rc_missile")
        keys = 0
        if weapon == "remote" and rc:
            if target is not None:
                gd = math.degrees(math.atan2(target["x"] - rc["x"], -(target["y"] - rc["y"]))) % 360.0
                diff = angdiff(gd, float(rc.get("angle", mang)))
                if diff < -4: keys |= L
                elif diff > 4: keys |= R
                thought = "遥控"
            out["left"] = bool(keys & L); out["right"] = bool(keys & R)
            out["thought"] = thought
            prev_fire = False
            out_f.write(json.dumps(out) + "\n"); out_f.flush()
            continue
        if weapon == "remote" and not rc and target is not None:
            gd = math.degrees(math.atan2(target["x"] - mx, -(target["y"] - my))) % 360.0
            if abs(angdiff(gd, mang)) < 12.0 and 2 <= bfs_dist_to(target) <= 6 and los_clear(mx, my, target["x"], target["y"], S, blocked, w, h) and not prev_fire:
                want_fire = True; thought = "遥控弹"

        # ---------- movement via probe MPC ----------
        crates = obs.get("crates") or []
        crate_cells = [cell_of(c["x"], c["y"], S, w, h) for c in crates]
        want_crate = weapon == "bullet" and bool(crates)
        # goal heading for aiming
        aim_heading = best_shot[1] if (best_shot and best_shot[0] > 26.0) else None
        # waypoint: BFS toward target cell / crate
        waypoint = None
        goal_cell = None
        if want_crate:
            cc = min(crate_cells, key=lambda c: dist_me.get(c, 99))
            if dist_me.get(cc, 99) <= 7:
                goal_cell = cc
        if goal_cell is None and target is not None and bfs_dist_to(target) > 3:
            goal_cell = cell_of(target["x"], target["y"], S, w, h)
        if goal_cell is not None and goal_cell != my_cell:
            # walk from goal back to neighbor of my_cell using dist_me gradient
            cur = goal_cell
            guard = 0
            while dist_me.get(cur, 99) > 1 and guard < 60:
                nxt = None
                for n in adj.get(cur, ()):
                    if dist_me.get(n, 99) == dist_me.get(cur, 99) - 1:
                        nxt = n; break
                if nxt is None:
                    break
                cur = nxt; guard += 1
            waypoint = ((cur[0] + 0.5) * S, (cur[1] + 0.5) * S)
        enemy_cells = [cell_of(e["x"], e["y"], S, w, h) for e in enemies]
        dist_enemy = bfs_cached(maze_key, adj, enemy_cells[0]) if enemy_cells else {}
        # probe survival
        probe_res = {}
        if sim is not None:
            stride = len(tanks)
            my_idx = next((i for i, t in enumerate(tanks) if int(t["id"]) == my_id), 0)
            if stride <= 2:
                idxs, hh = PROBE_IDX, 13
            elif stride <= 4:
                idxs, hh = PROBE_IDX, 12
            elif stride <= 6:
                idxs, hh = PROBE_IDX[:13] + [54], 11
            else:
                idxs, hh = PROBE_IDX[:11] + [54], 11
            try:
                res = sim.probe_raw(probe_raw_for(stride, my_idx, idxs, hh), stride, hh, watch=my_id)
                probe_res = {idxs[j]: res[j] for j in range(len(idxs))}
            except Exception:
                probe_res = {}
        best = None
        _los_cache = {}
        _mr = math.radians(mang); _cosm = math.cos(_mr); _sinm = math.sin(_mr)
        cand_idx = sorted(probe_res.keys()) if probe_res else list(range(len(PLANS)))
        for i in cand_idx:
            p = PLANS[i]
            _lx, _ly, _da, _cums, _mv = PLAN_KIN[i]
            ex = mx + (_lx * _cosm + _ly * _sinm) * S
            ey = my + (_lx * _sinm - _ly * _cosm) * S
            eang = (mang + _da) % 360.0
            ex = min(max(ex, 0.3 * S), w * S - 0.3 * S)
            ey = min(max(ey, 0.3 * S), h * S - 0.3 * S)
            ecell = cell_of(ex, ey, S, w, h)
            score = 0.0
            if i in probe_res:
                ht = probe_res[i].get("hit_tick")
                if ht is not None:
                    score -= 600.0 - ht * 18.0
            if phase == "aftermath" or not enemies:
                score += 0.0
            else:
                d_en = dist_enemy.get(ecell, 12)
                score -= abs(min(d_en, 8) - 3.2) * 3.2
                _los = False
                if target is not None:
                    if ecell not in _los_cache:
                        _los_cache[ecell] = los_clear((ecell[0]+0.5)*S, (ecell[1]+0.5)*S, target["x"], target["y"], S, blocked, w, h)
                    _los = _los_cache[ecell]
                if _los:
                    score += 7.0
                    # enemy aiming at us?
                    gd = math.degrees(math.atan2(ex - target["x"], -(ey - target["y"]))) % 360.0
                    if abs(angdiff(gd, float(target["angle"]))) < 14.0:
                        score -= 6.0
                if want_crate and crate_cells:
                    dc = min(dist_me.get(c, 99) for c in crate_cells)
                    # distance from end cell to crate via approx euclidean cells
                    dc2 = min(abs(ecell[0] - c[0]) + abs(ecell[1] - c[1]) for c in crate_cells)
                    score -= dc2 * 2.4
                if waypoint is not None:
                    score -= math.hypot(ex - waypoint[0], ey - waypoint[1]) / S * 2.0
                if aim_heading is not None:
                    _rel = angdiff(aim_heading, mang)
                    mind = min(abs(_rel - c) for c in _cums)
                    score += max(0.0, 14.0 - mind / 2.5)
                # dead-end penalty
                if len(adj.get(ecell, ())) <= 1:
                    score -= 5.0
                # teammate crowding
                for t in teammates:
                    if math.hypot(ex - t["x"], ey - t["y"]) < 0.9 * S:
                        score -= 6.0
                # enemy body proximity (ram / point blank danger)
                for e in enemies:
                    d = math.hypot(ex - e["x"], ey - e["y"])
                    if d < 0.75 * S:
                        score -= 10.0
            # remembered mines (incl cloaked)
            for (mnx, mny, _o) in remembered_mines:
                d = math.hypot(ex - mnx, ey - mny)
                if d < 0.62 * S:
                    score -= 80.0
                elif d < 1.0 * S:
                    score -= 12.0
            # visible mines not yet settled
            for mn in obs.get("mines") or []:
                d = math.hypot(ex - mn["x"], ey - mn["y"])
                if d < 0.62 * S:
                    score -= 80.0
            # slight preference for moving
            score += _mv * (0.0 if phase == 'aftermath' else 0.03)
            if best is None or score > best[0]:
                best = (score, p)
        keys = best[1][0] if best else 0
        out["forward"] = bool(keys & F); out["backward"] = bool(keys & B)
        out["left"] = bool(keys & L); out["right"] = bool(keys & R)
        # fire rising-edge management (gatling holds)
        fire_out = want_fire
        if weapon != "gatling" and prev_fire and want_fire:
            fire_out = False
        out["fire"] = bool(fire_out)
        prev_fire = bool(fire_out)
        if thought == "巡逻" and target is not None:
            thought = "接敌" if bfs_dist_to(target) <= 3 else "迂回"
        if phase == "aftermath":
            thought = "残局保命"
            out["fire"] = False; prev_fire = False
        out["thought"] = thought
        if my_team is not None and target is not None and tick - last_say_tick >= 40:
            out["say"] = f"atk{int(target['id'])}@{int(target['x']//S)},{int(target['y']//S)}"
            last_say_tick = tick
        out_f.write(json.dumps(out, ensure_ascii=False) + "\n"); out_f.flush()

if __name__ == "__main__":
    main()
