#!/usr/bin/env python3
"""Tank bot v1: BFS navigation + bounce-aware aiming (trace_bullet_hit) + probe-based dodging."""
import json
import math
import sys
import time
from collections import deque
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from sim_client import SimClient  # noqa

F, B, L, R, FIRE = 1, 2, 4, 8, 16

sim = SimClient()
sim.rules()

maze_cache = {"key": None}
state = {"last_fire_tick": -10, "last_say": -10, "last_mine": -100, "prev_fire": False,
         "slow": 0, "warm": False, "ema": 0.0, "mines": []}


def build_maze(maze):
    S = float(maze["scale"])
    W, H = int(maze["width"]), int(maze["height"])
    # blocked edges
    hwall = set()  # (i,j): wall on top edge of cell (i,j) -> between (i,j-1),(i,j)
    vwall = set()  # (i,j): wall on left edge of cell (i,j) -> between (i-1,j),(i,j)
    for x1, y1, x2, y2 in maze["walls"]:
        if abs(y1 - y2) < 1e-6:
            j = round(y1 / S)
            a, b = sorted((round(x1 / S), round(x2 / S)))
            for i in range(a, b):
                hwall.add((i, j))
        elif abs(x1 - x2) < 1e-6:
            i = round(x1 / S)
            a, b = sorted((round(y1 / S), round(y2 / S)))
            for j in range(a, b):
                vwall.add((i, j))
    nbrs = {}
    for i in range(W):
        for j in range(H):
            n = []
            if j > 0 and (i, j) not in hwall:
                n.append((i, j - 1))
            if j < H - 1 and (i, j + 1) not in hwall:
                n.append((i, j + 1))
            if i > 0 and (i, j) not in vwall:
                n.append((i - 1, j))
            if i < W - 1 and (i + 1, j) not in vwall:
                n.append((i + 1, j))
            nbrs[(i, j)] = n
    return {"S": S, "W": W, "H": H, "nbrs": nbrs}


def bfs(mz, src):
    dist = {src: 0}
    dq = deque([src])
    nb = mz["nbrs"]
    while dq:
        c = dq.popleft()
        for n in nb[c]:
            if n not in dist:
                dist[n] = dist[c] + 1
                dq.append(n)
    return dist


def angdiff(a, b):
    return (a - b + 180.0) % 360.0 - 180.0


def bearing(dx, dy):
    return math.degrees(math.atan2(dx, -dy)) % 360.0


def decide(obs, line):
    t0 = time.time()
    tick = obs.get("tick", 0)
    my_id = int(obs.get("my_id", 0))
    tanks = obs.get("tanks") or []
    me_t = None
    my_idx = 0
    for idx, t in enumerate(tanks):
        if int(t.get("id", -1)) == my_id:
            me_t = t
            my_idx = idx
    me = {**(me_t or {}), **(obs.get("me") or {})}
    out = {"round": obs.get("round"), "tick": tick, "forward": False, "backward": False,
           "left": False, "right": False, "fire": False}
    if not me.get("alive"):
        state["prev_fire"] = False
        return out
    my_team = me.get("team")
    mz_key = (obs.get("round"), obs["maze"]["width"], obs["maze"]["height"], len(obs["maze"]["walls"]))
    if maze_cache["key"] != mz_key:
        maze_cache["key"] = mz_key
        maze_cache["mz"] = build_maze(obs["maze"])
    mz = maze_cache["mz"]
    S = mz["S"]
    unit = S / 50.0

    sim.load_obs(line)

    mx, my, ang = float(me["x"]), float(me["y"]), float(me["angle"])
    enemies, mates = [], []
    for t in tanks:
        if int(t["id"]) == my_id or not t.get("alive"):
            continue
        if my_team is not None and t.get("team") == my_team:
            mates.append(t)
        else:
            enemies.append(t)
    enemy_ids = {int(t["id"]) for t in enemies}
    weapon = me.get("weapon") or "bullet"
    equip = me.get("equipment") or {}
    ekind = equip.get("kind") if isinstance(equip, dict) else None

    my_cell = (min(max(int(mx // S), 0), mz["W"] - 1), min(max(int(my // S), 0), mz["H"] - 1))
    dist_me = bfs(mz, my_cell)

    def cell_of(x, y):
        return (min(max(int(x // S), 0), mz["W"] - 1), min(max(int(y // S), 0), mz["H"] - 1))

    # ---- target selection (by maze path distance)
    tgt = None
    tdist = 999
    for t in enemies:
        d = dist_me.get(cell_of(t["x"], t["y"]), 999)
        if d < tdist:
            tdist, tgt = d, t
    # crates
    crate_t = None
    cdist = 999
    for c in obs.get("crates") or []:
        d = dist_me.get(cell_of(c["x"], c["y"]), 999)
        if d < cdist:
            cdist, crate_t = d, c
    use_crate = False
    if crate_t is not None and weapon == "bullet" and not ekind:
        if cdist <= 10 and (tgt is None or cdist <= tdist + 5):
            use_crate = True
    elif crate_t is not None and weapon == "bullet" and ekind and cdist <= 2:
        use_crate = False

    # ---- shot scan
    nT = len(tanks)
    heavy = nT >= 5 or state["ema"] > 9.0
    best = None  # (cost, k, info)
    shot0 = None
    can_shoot_normal = (weapon in ("bullet", "laser", "gatling", "homing", "frag", "death_ray", "remote", "mine"))
    rad_ang_list = []
    scan_pen = 0
    if enemies:
        muz = 0.28125 * S
        speed = 0.09 * S
        maxt = 120 if weapon != "bullet" else 90
        if nT >= 5:
            maxt = 60
        krange = range(-18, 18) if nT <= 4 and state["ema"] < 8.0 else range(-9, 10)
        for k in krange:
            if (time.time() - t0) * 1000 > 11:
                break
            a = ang + 10.0 * k
            r = math.radians(a)
            sx, sy = math.sin(r), -math.cos(r)
            tr = sim.trace_bullet_hit(mx + sx * muz, my + sy * muz, sx * speed, sy * speed,
                                      owner=my_id, max_ticks=maxt, ticks_left=250)
            ht = tr.get("hit_tank")
            if ht is None or int(ht) not in enemy_ids:
                continue
            if tr.get("hit_shield") and weapon in ("bullet",):
                continue
            ticks = tr.get("ticks", 100)
            bounces = tr.get("bounces", 0)
            cost = abs(k) * 2.0 + ticks * 0.15 + bounces * 6.0
            if k == 0:
                shot0 = (cost, k, tr)
            if best is None or cost < best[0]:
                best = (cost, k, tr)
    if shot0 is not None and weapon != "death_ray":
        best = shot0
    if weapon == "death_ray" and enemies:
        e = min(enemies, key=lambda t: math.hypot(t["x"] - mx, t["y"] - my))
        if math.hypot(e["x"] - mx, e["y"] - my) < 9 * S:
            d = angdiff(bearing(e["x"] - mx, e["y"] - my), ang)
            k = int(round(d / 10.0))
            best = (0, k, {"bounces": 0, "ticks": 10})
            if abs(d - 10.0 * k) > 5.5:
                best = (0, k, {"bounces": 0, "ticks": 10})
        else:
            best = None
    shot_k = best[1] if best else None
    direct = bool(best) and best[2].get("bounces", 0) == 0 and best[2].get("ticks", 99) <= 60

    # ---- navigation
    wp = None
    nav_target = None
    if use_crate:
        nav_target = (crate_t["x"], crate_t["y"])
    elif tgt is not None:
        nav_target = (tgt["x"], tgt["y"])
    want = 0
    if nav_target is not None:
        tc = cell_of(*nav_target)
        if tc == my_cell:
            wp = nav_target
        else:
            dist_t = bfs(mz, tc)
            cur = dist_t.get(my_cell, 999)
            cand = [n for n in mz["nbrs"][my_cell] if dist_t.get(n, 999) < cur]
            if cand:
                n = cand[0]
                wp = ((n[0] + 0.5) * S, (n[1] + 0.5) * S)
                # look ahead one more if straight
                nn = [m for m in mz["nbrs"][n] if dist_t.get(m, 999) < dist_t.get(n, 999)]
                if nn and (nn[0][0] - n[0], nn[0][1] - n[1]) == (n[0] - my_cell[0], n[1] - my_cell[1]):
                    wp = ((nn[0][0] + 0.5) * S, (nn[0][1] + 0.5) * S)
                # keep centered on the current cell when changing direction
                cx, cy = (my_cell[0] + 0.5) * S, (my_cell[1] + 0.5) * S
                dxn, dyn = n[0] - my_cell[0], n[1] - my_cell[1]
                off = abs(mx - cx) if dyn != 0 else abs(my - cy)
                if off > 0.18 * S:
                    wp = (cx, cy) if math.hypot(mx - cx, my - cy) > 0.2 * S else wp
            else:
                wp = nav_target

    nom = 0
    fire_want = False
    thought = ""
    prev_fire_tick = state["last_fire_tick"]

    # ---- special weapon states
    frag = me.get("my_frag")
    rc = me.get("my_rc_missile")
    gat = me.get("gatling") or {}
    latched = bool(me.get("trigger_latched"))
    can_press = not latched and not state["prev_fire"]

    steer_only = False
    if rc:
        # steer missile toward nearest enemy
        thought = "遥控"
        if enemies:
            e = min(enemies, key=lambda t: math.hypot(t["x"] - rc["x"], t["y"] - rc["y"]))
            want_a = bearing(e["x"] - rc["x"], e["y"] - rc["y"])
            rcell = cell_of(rc["x"], rc["y"])
            ecell = cell_of(e["x"], e["y"])
            if rcell != ecell:
                dt = bfs(mz, ecell)
                cur = dt.get(rcell, 999)
                cn = [q for q in mz["nbrs"][rcell] if dt.get(q, 999) < cur]
                if cn:
                    q = cn[0]
                    want_a = bearing((q[0] + 0.5) * S - rc["x"], (q[1] + 0.5) * S - rc["y"])
            d = angdiff(want_a, float(rc.get("angle", 0)))
            if d > 4:
                nom = R
            elif d < -4:
                nom = L
        steer_only = True
    elif frag and weapon == "frag":
        thought = "引爆"
        for e in enemies:
            de = math.hypot(e["x"] - frag["x"], e["y"] - frag["y"])
            dm = math.hypot(mx - frag["x"], my - frag["y"])
            if de < 1.7 * S and dm > 3.0 * S and can_press:
                fire_want = True
        if not fire_want and can_press and math.hypot(mx - frag["x"], my - frag["y"]) > 400 and enemies:
            pass
    else:
        # movement nominal
        if shot_k is not None and (direct or weapon != "bullet"):
            thought = "瞄准"
            if shot_k > 0:
                nom = R
            elif shot_k < 0:
                nom = L
            else:
                nom = 0
        elif wp is not None:
            thought = "追击" if not use_crate else "拾箱"
            d = angdiff(bearing(wp[0] - mx, wp[1] - my), ang)
            if abs(d) > 100:
                # reverse is slower; just turn then go
                nom = R if d > 0 else L
            else:
                if d > 6:
                    nom |= R
                elif d < -6:
                    nom |= L
                if abs(d) < 28:
                    nom |= F
        # fire decisions
        if shot_k is not None and shot_k == 0 and can_press:
            tr = best[2]
            if weapon in ("bullet", "laser", "homing", "frag", "death_ray", "remote"):
                fire_want = True
            elif weapon == "gatling":
                fire_want = True
            if ekind == "el_toro" and weapon == "bullet":
                # charge only when close
                if math.hypot(tgt["x"] - mx, tgt["y"] - my) > 2.6 * S or tr.get("bounces", 0) > 0:
                    pass
        if weapon == "gatling" and (gat.get("active") or gat.get("spinning")):
            fire_want = shot_k is not None and abs(shot_k) <= 2
            if gat.get("shots_left", 0) == 0 and gat.get("active"):
                fire_want = False
            nom &= ~F
        if weapon == "mine" and me.get("mines_left", 0) > 0 and tgt is not None and can_press:
            if tick - state["last_mine"] > 6:
                fire_want = True
                state["last_mine"] = tick
        if weapon == "death_ray" and fire_want:
            thought = "死光"
        if shot_k is None and weapon not in ("mine",):
            pass
        if weapon == "gatling" and not (gat.get("active") or gat.get("spinning")):
            if shot_k is not None and shot_k == 0 and can_press:
                fire_want = True

    # el_toro: avoid accidental fire unless a close aligned enemy
    if ekind == "el_toro" and equip.get("phase") == "ready" and weapon == "bullet":
        if not (tgt is not None and shot_k == 0 and math.hypot(tgt["x"] - mx, tgt["y"] - my) < 2.4 * S):
            if fire_want and False:
                pass
            # still allow normal shooting? firing triggers charge -> suppress unless close
            fire_want = False
        else:
            fire_want = True
    if ekind == "el_toro" and equip.get("phase") in ("charge", "running"):
        fire_want = False

    just_fired = (tick - state["last_fire_tick"] <= 1)
    if just_fired:
        nom &= ~F

    # ---- hidden-mine memory
    if state.get("round") != obs.get("round") or tick == 0:
        state["round"] = obs.get("round")
        state["mines"] = []
    for ev in obs.get("events") or []:
        if ev.get("kind") == "detonated" and ev.get("weapon") == "mine":
            state["mines"] = [m for m in state["mines"] if math.hypot(m[0] - ev["x"], m[1] - ev["y"]) > 0.5 * S]
    for mn in obs.get("mines") or []:
        if not any(math.hypot(m[0] - mn["x"], m[1] - mn["y"]) < 0.2 * S for m in state["mines"]):
            if mn.get("settled", True):
                state["mines"].append((mn["x"], mn["y"]))
    mem_mines = state["mines"]

    def hits_mine(c):
        if not mem_mines:
            return False
        x, y, a = mx, my, ang
        sp = 4.0 * unit
        for _ in range(10):
            if c & L:
                a -= 10
            if c & R:
                a += 10
            r = math.radians(a)
            if c & F:
                x += math.sin(r) * sp
                y -= math.cos(r) * sp
            if c & B:
                x -= math.sin(r) * sp * 0.6
                y += math.cos(r) * sp * 0.6
            for m in mem_mines:
                if math.hypot(m[0] - x, m[1] - y) < 0.5 * S:
                    return True
        return False

    # ---- danger probe
    cands = [nom, 0, F, B, F | L, F | R, B | L, B | R, L, R]
    if mem_mines:
        ok = [c for c in cands if not hits_mine(c)]
        if ok:
            if nom not in ok:
                nom = ok[0] if 0 not in ok else (0 if True else ok[0])
                # prefer something resembling nominal
                nom = max(ok, key=lambda c: bin(c & nom).count("1") * 2 - bin(c ^ nom).count("1"))
            cands = ok
    if just_fired:
        cands = [c & ~F for c in cands]
    seen = []
    for c in cands:
        if c not in seen:
            seen.append(c)
    cands = seen
    if rc or me.get("control_locked") or (weapon == "death_ray" and False):
        choice = nom
    else:
        H = 14
        holds = (5, 12) if not heavy else (6,)
        plans = []
        meta = []
        n = len(tanks)
        for c in cands:
            for h in holds:
                plan = []
                for t in range(H):
                    row = [0] * n
                    row[my_idx] = c if t < h else 0
                    plan.append(row)
                plans.append(plan)
                meta.append((c, h))
        res = None
        if (time.time() - t0) * 1000 < 13:
            try:
                res = sim.probe(plans, my_id)
            except Exception:
                res = None
        choice = nom
        if res:
            def surv(i):
                ht = res[i].get("hit_tick")
                return 99 if ht is None else ht
            # nominal safety = both holds
            nom_idx = [i for i, m in enumerate(meta) if m[0] == nom]
            nom_safe = all(surv(i) == 99 for i in nom_idx)
            if nom_safe:
                choice = nom
            else:
                safe = {}
                for i, m in enumerate(meta):
                    safe.setdefault(m[0], []).append(surv(i))
                full_safe = [c for c, v in safe.items() if min(v) == 99]
                if full_safe:
                    # prefer closest to nominal
                    def sim_score(c):
                        return (bin(c & nom).count("1") * 2 - bin(c ^ nom).count("1"),
                                1 if c else 0)
                    choice = max(full_safe, key=sim_score)
                    thought = "闪避"
                else:
                    part = [(max(v), c) for c, v in safe.items()]
                    # best average survival
                    choice = max(safe.items(), key=lambda kv: (sum(kv[1]), kv[0] == 0))[0]
                    thought = "闪避"
    keys = choice
    if just_fired:
        keys &= ~F
    out["forward"] = bool(keys & F)
    out["backward"] = bool(keys & B)
    out["left"] = bool(keys & L)
    out["right"] = bool(keys & R)
    # fire safety: if dodging with danger, still fire is fine; but never fire if latch problem
    gatling_hold = weapon == "gatling" and (gat.get("active") or gat.get("spinning")) and fire_want
    if fire_want and (can_press or gatling_hold):
        out["fire"] = True
    if out["fire"]:
        state["last_fire_tick"] = tick
    state["prev_fire"] = out["fire"] and not gatling_hold
    out["thought"] = thought[:8]
    if my_team is not None and tick - state["last_say"] >= 25 and tick > 0:
        if tgt is not None:
            out["say"] = "tgt %d@%d,%d" % (int(tgt["id"]), int(tgt["x"] // S), int(tgt["y"] // S))
            state["last_say"] = tick
    el = (time.time() - t0) * 1000
    state["ema"] = state["ema"] * 0.9 + el * 0.1
    if el > 18:
        state["slow"] += 1
    return out


def main():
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
        try:
            out = decide(obs, line)
        except Exception as e:  # never crash
            sys.stderr.write("ERR %r\n" % (e,))
            out = {"round": obs.get("round"), "tick": obs.get("tick"), "forward": False,
                   "backward": False, "left": False, "right": False, "fire": False}
        sys.stdout.write(json.dumps(out, ensure_ascii=False) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
