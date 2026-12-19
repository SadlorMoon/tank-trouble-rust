#!/usr/bin/env python3
"""Probe-dodge + trace-shoot bot (Python, ctypes sim)."""
import json, math, sys, time, gc
from collections import deque
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from sim_client import SimClient

sim = SimClient()
sim.rules()
gc.collect(); gc.freeze(); gc.disable()

F, B, L, R, FIRE = 1, 2, 4, 8, 16
PLAN_T = 22

class Grid:
    def __init__(self, maze):
        self.S = float(maze.get("scale", 64.0))
        self.w = int(maze["width"]); self.h = int(maze["height"])
        S = self.S
        self.block = set()
        for x1, y1, x2, y2 in maze.get("walls", []):
            if abs(y1 - y2) < 1e-6:
                k = int(round(y1 / S)); a = int(round(min(x1, x2) / S)); b = int(round(max(x1, x2) / S))
                for i in range(a, b):
                    self.block.add(((i, k - 1), (i, k))); self.block.add(((i, k), (i, k - 1)))
            elif abs(x1 - x2) < 1e-6:
                k = int(round(x1 / S)); a = int(round(min(y1, y2) / S)); b = int(round(max(y1, y2) / S))
                for j in range(a, b):
                    self.block.add(((k - 1, j), (k, j))); self.block.add(((k, j), (k - 1, j)))
        self.cache = {}
        self.avoid = set()
        self.mines = {}

    def cell(self, x, y):
        return (min(self.w - 1, max(0, int(x / self.S))), min(self.h - 1, max(0, int(y / self.S))))

    def nbrs(self, c):
        i, j = c
        for d in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            n = (i + d[0], j + d[1])
            if 0 <= n[0] < self.w and 0 <= n[1] < self.h and (c, n) not in self.block:
                yield n

    def dist_from(self, src):
        key = (src, frozenset(self.avoid))
        if key in self.cache:
            return self.cache[key]
        d = {src: 0}; q = deque([src])
        while q:
            c = q.popleft()
            if c in self.avoid and c != src:
                continue
            for n in self.nbrs(c):
                if n not in d:
                    d[n] = d[c] + 1; q.append(n)
        if len(self.cache) > 300:
            self.cache.clear()
        self.cache[key] = d
        return d

    def center(self, c):
        return ((c[0] + 0.5) * self.S, (c[1] + 0.5) * self.S)


def ang_to(dx, dy):
    return math.degrees(math.atan2(dx, -dy)) % 360.0

def adiff(a, b):
    return (a - b + 180.0) % 360.0 - 180.0

grid = None; grid_key = None
prev_fire = False
last_thought = ""; last_thought_tick = -99; last_say_tick = -99
stuck_pos = None; stuck_ticks = 0; backoff = 0
mates_target = {}

def emit(out):
    sys.stdout.write(json.dumps(out, ensure_ascii=False) + "\n"); sys.stdout.flush()

def decide(obs, line):
    global T0
    T0 = time.perf_counter()
    global grid, grid_key, prev_fire, last_thought, last_thought_tick, last_say_tick
    global stuck_pos, stuck_ticks, backoff
    tick = obs.get("tick", 0); rnd = obs.get("round")
    out = {"round": rnd, "tick": tick, "forward": False, "backward": False, "left": False, "right": False, "fire": False}
    my_id = int(obs.get("my_id", 0))
    tanks = obs.get("tanks") or []
    my_idx = next((i for i, t in enumerate(tanks) if int(t.get("id", -1)) == my_id), None)
    if my_idx is None:
        return out
    me = dict(tanks[my_idx]); me.update(obs.get("me") or {})
    if not me.get("alive"):
        prev_fire = False
        return out
    maze = obs["maze"]
    key = (rnd, len(maze.get("walls", [])), maze.get("width"), maze.get("height"))
    if key != grid_key:
        grid = Grid(maze); grid_key = key
    S = grid.S
    sim.load_obs(line)
    for mn in obs.get("mines") or []:
        if mn.get("settled"):
            grid.mines[(round(mn["x"]), round(mn["y"]))] = grid.cell(mn["x"], mn["y"])
    for ev in obs.get("events") or []:
        if ev.get("kind") == "detonated" and ev.get("weapon") == "mine":
            for k in list(grid.mines):
                if abs(k[0] - ev["x"]) < 8 and abs(k[1] - ev["y"]) < 8:
                    del grid.mines[k]
    grid.avoid = set(grid.mines.values())
    my_team = me.get("team")
    for m in obs.get("team_msgs") or []:
        txt = m.get("text", "")
        if txt.startswith("T"):
            try:
                mates_target[m.get("from")] = (int(txt[1:].split()[0]), tick)
            except Exception:
                pass
    def is_enemy(t):
        if int(t.get("id", -1)) == my_id or not t.get("alive"):
            return False
        return my_team is None or t.get("team") != my_team
    enemies = [t for t in tanks if is_enemy(t)]
    enemy_ids = set(int(t["id"]) for t in enemies)
    mx, my = me["x"], me["y"]; ang = float(me["angle"])
    mycell = grid.cell(mx, my)
    dmap = grid.dist_from(mycell)
    weapon = me.get("weapon", "bullet")
    thought = "巡逻"
    say = None

    # remote missile steering
    rc = me.get("my_rc_missile")
    if rc:
        if enemies:
            tgt = min(enemies, key=lambda t: math.hypot(t["x"] - rc["x"], t["y"] - rc["y"]))
            rcell = grid.cell(rc["x"], rc["y"]); tc = grid.cell(tgt["x"], tgt["y"])
            dm = grid.dist_from(tc)
            gx, gy = tgt["x"], tgt["y"]
            if rcell != tc and rcell in dm:
                best = min(grid.nbrs(rcell), key=lambda n: dm.get(n, 999), default=None)
                if best is not None:
                    gx, gy = grid.center(best)
            want = ang_to(gx - rc["x"], gy - rc["y"])
            cur = ang_to(rc["vx"], rc["vy"]) if (rc["vx"] or rc["vy"]) else rc["angle"]
            d = adiff(want, cur)
            out["left"] = d < -4; out["right"] = d > 4
        out["thought"] = "遥控"
        return out
    if me.get("control_locked"):
        return out

    # target selection
    target = None; tdist = 999
    focus = None
    for fr, (tid, tk) in mates_target.items():
        if tick - tk < 60:
            focus = tid
    for t in enemies:
        d = dmap.get(grid.cell(t["x"], t["y"]), 99)
        if focus is not None and int(t["id"]) == focus:
            d -= 2
        if d < tdist:
            tdist = d; target = t

    # shooting scan
    muzzle = 0.28125 * S; spd = 0.09 * S
    want_fire = False; aim_turn = None
    blocked_shot = weapon in ("mine", "remote", "homing", "death_ray") or (weapon == "frag" and me.get("my_frag"))
    if enemies and weapon in ("bullet", "laser", "frag", "gatling", "remote", "homing") and not me.get("my_frag"):
        maxt = {"laser": 124, "gatling": 40, "homing": 50, "frag": 80}.get(weapon, 75)
        best = None
        for k in range(-9, 10):
            a = ang + 10 * k
            r = math.radians(a); sx, sy = math.sin(r), -math.cos(r)
            tr = sim.trace_bullet_hit(mx + sx * muzzle, my - sy * -muzzle if False else my + sy * muzzle, sx * spd, sy * spd, owner=my_id, max_ticks=maxt, ticks_left=250)
            ht = tr.get("hit_tank")
            if ht is not None and int(ht) in enemy_ids and (weapon != "bullet" or not tr.get("hit_shield")):
                cost = abs(k) * 3 + tr.get("ticks", 0) * 0.05
                if best is None or cost < best[0]:
                    best = (cost, k, tr.get("ticks", 0))
        if best is not None:
            aim_turn = best[1]
            if best[1] == 0:
                want_fire = True
    # weapon-specific firing
    if target is not None:
        tdx, tdy = target["x"] - mx, target["y"] - my
        edist = math.hypot(tdx, tdy)
        if weapon == "death_ray":
            if abs(adiff(ang_to(tdx, tdy), ang)) < 6:
                want_fire = True
            else:
                aim_turn = 1 if adiff(ang_to(tdx, tdy), ang) > 0 else -1
        elif weapon == "homing":
            if aim_turn == 0:
                want_fire = True
        elif weapon == "remote":
            if aim_turn == 0 or tdist <= 5:
                want_fire = True
        elif weapon == "mine":
            mates_near = any(t.get("alive") and int(t["id"]) != my_id and not is_enemy(t) and math.hypot(t["x"] - mx, t["y"] - my) < 2.5 * S for t in tanks)
            if tdist <= 3 and tick % 10 == 0 and not mates_near:
                want_fire = True
        elif weapon == "el_toro" or (me.get("equipment") or {}).get("kind") == "el_toro":
            if aim_turn == 0 and edist > 3 * S:
                want_fire = False  # avoid charging from far
        if (me.get("equipment") or {}).get("kind") == "el_toro" and weapon == "bullet":
            # charging is fire rising edge: only when close & aligned
            if want_fire and edist > 2.5 * S:
                want_fire = False
        if weapon == "bullet" and edist < 0.9 * S:
            if abs(adiff(ang_to(tdx, tdy), ang)) < 15:
                want_fire = True
            if me.get("live_bullets", 0) >= me.get("max_bullets", 5):
                backoff = max(backoff, 3)
        frag = me.get("my_frag")
        if frag:
            for t in enemies:
                if math.hypot(t["x"] - frag["x"], t["y"] - frag["y"]) < 0.9 * S and math.hypot(mx - frag["x"], my - frag["y"]) > 1.5 * S:
                    want_fire = True
    # fire edge handling
    fire = False
    if want_fire:
        if weapon == "gatling":
            fire = True
        elif weapon == "bullet":
            fire = not me.get("trigger_latched") and not prev_fire and me.get("live_bullets", 0) < me.get("max_bullets", 5)
        else:
            fire = not prev_fire
    elif weapon == "gatling" and (me.get("gatling") or {}).get("active") and aim_turn is not None and abs(aim_turn) <= 1:
        fire = True
    if fire:
        thought = "开火"

    # navigation desired keys
    dmv, dturn = 0, 0
    goal = None
    crates = obs.get("crates") or []
    if crates and weapon == "bullet":
        cbest = min(crates, key=lambda c: dmap.get(grid.cell(c["x"], c["y"]), 99))
        cd = dmap.get(grid.cell(cbest["x"], cbest["y"]), 99)
        if cd < tdist - 1 or target is None:
            goal = cbest; thought = "捡箱"
    if goal is None and target is not None:
        goal = target; thought = "追击" if thought == "巡逻" else thought
    if aim_turn is not None and aim_turn != 0 and abs(aim_turn) <= 9:
        dturn = R if aim_turn > 0 else L
        dmv = 0
        thought = "瞄准" if not fire else thought
    elif goal is not None:
        gc = grid.cell(goal["x"], goal["y"])
        if gc == mycell:
            gx, gy = goal["x"], goal["y"]
        else:
            gd = grid.dist_from(gc)
            nb = min(grid.nbrs(mycell), key=lambda n: gd.get(n, 999), default=None)
            gx, gy = grid.center(nb) if nb else (goal["x"], goal["y"])
            # stay centered when deviating
            cx, cy = grid.center(mycell)
            if nb and (abs(nb[0] - mycell[0]) and abs(my - cy) > 0.22 * S or abs(nb[1] - mycell[1]) and abs(mx - cx) > 0.22 * S):
                gx, gy = (cx + gx) / 2 if abs(nb[1]-mycell[1]) else gx, (cy + gy) / 2 if abs(nb[0]-mycell[0]) else gy
                gx, gy = (cx if abs(nb[1]-mycell[1]) else gx), (cy if abs(nb[0]-mycell[0]) else gy)
        # keep some distance from enemies when we have line (avoid trading close)
        d = adiff(ang_to(gx - mx, gy - my), ang)
        if abs(d) > 8:
            dturn = R if d > 0 else L
        if abs(d) < 50:
            dmv = F
        if goal is target and tdist == 0 and math.hypot(goal["x"] - mx, goal["y"] - my) < 0.9 * S:
            dmv = 0
    # stuck detection
    if stuck_pos and math.hypot(mx - stuck_pos[0], my - stuck_pos[1]) < 0.5 and dmv == F:
        stuck_ticks += 1
    else:
        stuck_ticks = 0
    stuck_pos = (mx, my)
    if stuck_ticks > 8:
        backoff = 8; stuck_ticks = 0
    if backoff > 0:
        backoff -= 1; dmv = B; dturn = dturn or R
    # never move forward right after firing a normal bullet
    if prev_fire and weapon == "bullet":
        if dmv == F:
            dmv = 0

    # probe dodge
    n = len(tanks)
    nalive = sum(1 for t in tanks if t.get("alive"))
    nproj = len(obs.get("bullets") or []) + len(obs.get("projectiles") or [])
    PT = PLAN_T if nalive <= 2 else (16 if nalive <= 4 else 12)
    if nproj > 25 or time.perf_counter() - T0 > 0.006:
        PT = min(PT, 10)
    if nproj > 60 or time.perf_counter() - T0 > 0.010:
        PT = 6
        PT = min(PT, 10)
    def row(k):
        r = [0] * n; r[my_idx] = k; return r
    moves = [0, F, B]; turns = [0, L, R]
    fires = [FIRE, 0] if fire else [0]
    plans = []; meta = []
    hold_fire = FIRE if (fire and weapon == "gatling") else 0
    for fb in fires:
        for mv in moves:
            for tn in turns:
                first = mv | tn | fb
                for cont in (0, 1):
                    rows = [row(first)]
                    if cont:
                        k2 = mv | tn | (hold_fire if fb else 0)
                        if fb and weapon == "bullet" and mv == F:
                            rows.append(row(tn)); rows += [row(mv | tn)] * (PT - 2)
                        else:
                            rows += [row(k2)] * (PT - 1)
                    else:
                        rows += [row(0)] * 3 + [row(mv | tn)] * (PT - 4) if False else [row(0)] * (PT - 1)
                    plans.append(rows); meta.append((fb, mv, tn, cont))
    for fb in (fires if (nalive <= 4 and time.perf_counter() - T0 < 0.008) else []):
        for tn in (L, R):
            for j in (3, 6, 9):
                for mv in (F, B):
                    rows = [row(tn | fb)] + [row(tn)] * (j - 1) + [row(mv)] * (PT - j)
                    plans.append(rows); meta.append((fb, 0, tn, 2))
    try:
        res = sim.probe(plans, my_id)
    except Exception:
        res = None
    choice = (FIRE if fire else 0, dmv, dturn)
    res2 = None
    if res and nalive <= 4 and nproj < 40 and time.perf_counter() - T0 < 0.005:
        eidx = [i for i, t in enumerate(tanks) if is_enemy(t)]
        plans2 = []
        for p_ in plans:
            r0 = list(p_[0])
            for i in eidx:
                r0[i] = FIRE
            plans2.append([r0] + p_[1:])
        try:
            res2 = sim.probe(plans2, my_id)
        except Exception:
            res2 = None
    if res:
        best = None
        for idx, ((fb, mv, tn, cont), r) in enumerate(zip(meta, res)):
            ht = r.get("hit_tick")
            surv = PT + 1 if ht is None else ht
            pref = (2 if mv != dmv else 0) + (1 if tn != dturn else 0) + (3 if (fb != 0) != fire else 0)
            score = surv * 10 - pref
            if res2 is not None:
                h2 = res2[idx].get("hit_tick")
                s2 = PT + 1 if h2 is None else h2
                score += 4 if s2 > PT else s2 * 0.1
            if best is None or score > best[0] + 1e-9:
                best = (score, fb, mv, tn, surv)
        if best:
            _, fb, mv, tn, surv = best
            if surv <= PT:
                thought = "危险"
            elif (fb, mv, tn) != choice:
                thought = "闪避"
            choice = (fb, mv, tn)
    fb, mv, tn = choice
    out["fire"] = bool(fb); out["forward"] = mv == F; out["backward"] = mv == B
    out["left"] = tn == L; out["right"] = tn == R
    prev_fire = out["fire"]
    if thought != last_thought and tick - last_thought_tick >= 5:
        out["thought"] = thought; last_thought = thought; last_thought_tick = tick
    if my_team is not None and target is not None and tick - last_say_tick >= 25:
        out["say"] = "T%d 集火 我在%d,%d" % (int(target["id"]), mycell[0], mycell[1])
        last_say_tick = tick
    return out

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
    except Exception as e:
        sys.stderr.write("err %r\n" % (e,))
        out = {"round": obs.get("round"), "tick": obs.get("tick")}
    emit(out)
