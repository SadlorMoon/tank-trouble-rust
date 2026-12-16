#!/usr/bin/env python3
"""Tank Trouble bot v1: bounce aim via sim.wasm, probe dodging, weapon handling."""
import json, math, os, sys
from collections import deque

_HERE = os.path.dirname(os.path.abspath(__file__))
try:
    sys.path.insert(0, _HERE)
    from sim_client import SimClient
    SIM_PATH = os.path.join(_HERE, "sim.wasm")
except Exception:
    SimClient = None
    SIM_PATH = None


def cross(ux, uy, vx, vy):
    return ux * vy - uy * vx


def seg_hit(px, py, qx, qy, ax, ay, bx, by):
    rx, ry = qx - px, qy - py
    sx, sy = bx - ax, by - ay
    den = cross(rx, ry, sx, sy)
    if abs(den) < 1e-9:
        return False
    t = cross(ax - px, ay - py, sx, sy) / den
    u = cross(ax - px, ay - py, rx, ry) / den
    return 0.0 <= t <= 1.0 and 0.0 <= u <= 1.0


def los_clear(x1, y1, x2, y2, walls):
    for w in walls:
        if seg_hit(x1, y1, x2, y2, w[0], w[1], w[2], w[3]):
            return False
    return True


def norm180(a):
    return (a + 180.0) % 360.0 - 180.0


def dist_pt_seg(px, py, ax, ay, bx, by):
    dx, dy = bx - ax, by - ay
    l2 = dx * dx + dy * dy
    if l2 < 1e-12:
        return math.hypot(px - ax, py - ay)
    t = ((px - ax) * dx + (py - ay) * dy) / l2
    t = max(0.0, min(1.0, t))
    return math.hypot(px - (ax + t * dx), py - (ay + t * dy))


class Nav:
    def __init__(self, maze):
        self.S = float(maze.get("scale", 128.0))
        self.w = int(maze.get("width", 3))
        self.h = int(maze.get("height", 3))
        self.walls = maze.get("walls") or []
        self.vblock = set()
        self.hblock = set()
        S = self.S
        for w in self.walls:
            x1, y1, x2, y2 = [float(v) for v in w]
            if abs(y1 - y2) < 1e-6:
                row = int(round(y1 / S))
                c1 = int(round(min(x1, x2) / S))
                c2 = int(round(max(x1, x2) / S))
                for c in range(c1, c2):
                    if 0 <= c < self.w and 0 <= row <= self.h:
                        self.vblock.add((c, row))
            elif abs(x1 - x2) < 1e-6:
                col = int(round(x1 / S))
                r1 = int(round(min(y1, y2) / S))
                r2 = int(round(max(y1, y2) / S))
                for r in range(r1, r2):
                    if 0 <= r < self.h and 0 <= col <= self.w:
                        self.hblock.add((col, r))

    def cell_of(self, x, y):
        return (min(self.w - 1, max(0, int(x // self.S))),
                min(self.h - 1, max(0, int(y // self.S))))

    def neighbors(self, c):
        x, y = c
        out = []
        if y > 0 and (x, y) not in self.vblock:
            out.append((x, y - 1))
        if y + 1 < self.h and (x, y + 1) not in self.vblock:
            out.append((x, y + 1))
        if x > 0 and (x, y) not in self.hblock:
            out.append((x - 1, y))
        if x + 1 < self.w and (x + 1, y) not in self.hblock:
            out.append((x + 1, y))
        return out

    def next_cell(self, start, goal):
        if start == goal:
            return goal
        q = deque([start])
        prev = {start: None}
        while q:
            c = q.popleft()
            if c == goal:
                break
            for n in self.neighbors(c):
                if n not in prev:
                    prev[n] = c
                    q.append(n)
        if goal not in prev:
            return None
        cur = goal
        while prev[cur] is not None and prev[cur] != start:
            cur = prev[cur]
        return cur

    def center(self, c):
        return ((c[0] + 0.5) * self.S, (c[1] + 0.5) * self.S)


def main():
    sim = None
    if SimClient is not None:
        try:
            sim = SimClient(SIM_PATH)
        except Exception:
            sim = None
    nav = None
    prev_fire = False
    last_say_tick = -100
    last_shot_tick = -100
    last_mine_tick = -100
    last_say_weapon = None
    last_move_check_tick = -100
    last_pos = None
    stuck_ticks = 0
    round_seen = -1
    last_aim_angle = None
    frag_age = 0

    ACTIONS = [0, 1, 2, 4, 8, 5, 9, 6, 10]
    PLAN_TICKS = 12

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            obs = json.loads(line)
        except Exception:
            continue
        if obs.get("type") == "end":
            break
        rnd = obs.get("round")
        tick = int(obs.get("tick", 0))
        if rnd != round_seen:
            round_seen = rnd
            prev_fire = False
            last_say_tick = -100
            last_shot_tick = -100
            last_mine_tick = -100
            last_say_weapon = None
            last_move_check_tick = -100
            last_pos = None
            stuck_ticks = 0
            nav = None
            last_aim_angle = None
            frag_age = 0
        if nav is None and obs.get("maze"):
            try:
                nav = Nav(obs["maze"])
            except Exception:
                nav = None
        me = obs.get("me") or {}
        my_id = int(obs.get("my_id", 0))
        my_team = me.get("team")
        tanks = obs.get("tanks") or []
        enemies = [t for t in tanks if t.get("alive") and int(t.get("id", -1)) != my_id
                   and (my_team is None or t.get("team") != my_team)]
        allies = [t for t in tanks if t.get("alive") and int(t.get("id", -1)) != my_id
                  and my_team is not None and t.get("team") == my_team]
        ally_ids = set(int(a.get("id", -1)) for a in allies)

        act = {"round": rnd, "tick": tick, "forward": False, "backward": False,
               "left": False, "right": False, "fire": False}
        if not me.get("alive") or not enemies:
            prev_fire = False
            act["thought"] = "" if not me.get("alive") else "待机"
            if me.get("alive") and sim is not None and obs.get("phase") == "aftermath":
                try:
                    sim.load_obs(obs)
                    nt = len(tanks)
                    plans = []
                    for mask in ACTIONS:
                        row = [0] * nt
                        if 0 <= my_id < nt:
                            row[my_id] = mask
                        plans.append([row] * PLAN_TICKS)
                    res = sim.probe(plans, watch=my_id)
                    best = None
                    for i, mask in enumerate(ACTIONS):
                        h = res[i].get("hit_tick")
                        kk = (2, 0, 0) if h is None else (1 if h >= PLAN_TICKS else 0, h, 0)
                        if best is None or kk > best[0]:
                            best = (kk, mask)
                    chosen = best[1] if best else 0
                    act["forward"] = bool(chosen & 1)
                    act["backward"] = bool(chosen & 2)
                    act["left"] = bool(chosen & 4)
                    act["right"] = bool(chosen & 8)
                    act["thought"] = "残局躲避"
                except Exception:
                    pass
            say = None
            if my_team is not None and not me.get("alive") and tick - last_say_tick >= 30:
                say = "我被击毁了，交给队友了"
                last_say_tick = tick
            if say:
                act["say"] = say
            print(json.dumps(act, ensure_ascii=False), flush=True)
            continue

        mx, my = float(me["x"]), float(me["y"])
        ang = float(me.get("angle", 0.0))
        S = nav.S if nav else float((obs.get("maze") or {}).get("scale", 128.0))
        walls = nav.walls if nav else []
        dist_fn = lambda t: math.hypot(float(t["x"]) - mx, float(t["y"]) - my)
        target = min(enemies, key=dist_fn)
        tx, ty = float(target["x"]), float(target["y"])
        dist = dist_fn(target)
        goal_ang = math.degrees(math.atan2(tx - mx, -(ty - my))) % 360.0
        diff_goal = norm180(goal_ang - ang)
        clear = los_clear(mx, my, tx, ty, walls)
        weapon = me.get("weapon", "bullet")
        equip = me.get("equipment") or {}
        thought = "追击"
        want_fire = False
        desired_keys = [False, False, False, False]  # f,b,l,r
        dodging = False

        if weapon != "bullet" and weapon != last_say_weapon and my_team is not None:
            # remember for chat below
            pass

        # ---------- weapon-specific decisions ----------
        if weapon == "remote":
            rc = me.get("my_rc_missile")
            if rc:
                thought = "遥控制导"
                rmx, rmy = float(rc["x"]), float(rc["y"])
                r_ang = float(rc.get("angle", ang))
                # missile angle heading convention like tank angle; use velocity fallback
                vx, vy = float(rc.get("vx", 0.0)), float(rc.get("vy", 0.0))
                if abs(vx) + abs(vy) > 1e-6:
                    r_ang = math.degrees(math.atan2(vx, -vy)) % 360.0
                tm = min(enemies, key=lambda t: math.hypot(float(t["x"]) - rmx, float(t["y"]) - rmy))
                want_m = math.degrees(math.atan2(float(tm["x"]) - rmx, -(float(tm["y"]) - rmy))) % 360.0
                dd = norm180(want_m - r_ang)
                if dd > 7.0:
                    desired_keys[3] = True
                elif dd < -7.0:
                    desired_keys[2] = True
                if abs(dd) < 12.0 and tick % 40 == 0:
                    thought = "遥控命中"
            else:
                thought = "遥控瞄准"
                if diff_goal > 5.0:
                    desired_keys[3] = True
                elif diff_goal < -5.0:
                    desired_keys[2] = True
                if abs(diff_goal) <= 12.0 and not prev_fire:
                    want_fire = True
                    thought = "遥控发射"
        elif weapon == "death_ray":
            dr = me.get("my_death_ray")
            if dr:
                thought = "死光蓄力" if dr.get("phase") == "charging" else "死光发射"
            else:
                thought = "死光瞄准"
                if diff_goal > 6.0:
                    desired_keys[3] = True
                elif diff_goal < -6.0:
                    desired_keys[2] = True
                if abs(diff_goal) <= 17.0 and not prev_fire:
                    want_fire = True
                    thought = "死光发射"
        elif weapon == "gatling":
            thought = "加特林瞄准"
            ally_block = False
            for a in allies:
                ax, ay = float(a["x"]), float(a["y"])
                dx, dy = tx - mx, ty - my
                ln = max(1e-6, math.hypot(dx, dy))
                tp = ((ax - mx) * dx + (ay - my) * dy) / (ln * ln)
                if -0.05 < tp < 1.15:
                    perp = abs((ax - mx) * dy - (ay - my) * dx) / ln
                    if perp < 0.55 * S:
                        ally_block = True
                        break
            if clear and abs(diff_goal) <= 16.0 and not ally_block:
                want_fire = True  # hold to warm up and fire
                thought = "加特林扫射"
            else:
                if diff_goal > 5.0:
                    desired_keys[3] = True
                elif diff_goal < -5.0:
                    desired_keys[2] = True
                if not clear:
                    thought = "加特林绕路"
        elif weapon == "frag":
            frag = me.get("my_frag")
            frag_age += 1 if frag else 0
            if not frag:
                frag_age = 0
            if frag:
                thought = "破片弹飞行"
                fx, fy = float(frag["x"]), float(frag["y"])
                near_enemy = min(math.hypot(float(e["x"]) - fx, float(e["y"]) - fy)
                                 for e in enemies)
                near_ally = min([math.hypot(float(a["x"]) - fx, float(a["y"]) - fy)
                                 for a in allies], default=1e9)
                self_dist = math.hypot(mx - fx, my - fy)
                can_det = bool(frag.get("can_detonate", True))
                if can_det and ((near_enemy < 1.8 * S) or (frag_age > 25 and near_enemy < 2.4 * S)) and self_dist > 1.6 * S and near_ally > 1.8 * S and not prev_fire:
                    want_fire = True
                    thought = "破片引爆"
                if diff_goal > 4.0:
                    desired_keys[3] = True
                elif diff_goal < -4.0:
                    desired_keys[2] = True
                if abs(diff_goal) < 35 and dist > 1.5 * S:
                    desired_keys[0] = True
            else:
                thought = "破片瞄准"
                if diff_goal > 5.0:
                    desired_keys[3] = True
                elif diff_goal < -5.0:
                    desired_keys[2] = True
                if clear and abs(diff_goal) <= 9.0 and not prev_fire:
                    want_fire = True
                    thought = "破片发射"
        elif weapon == "homing":
            thought = "追踪弹瞄准"
            if clear:
                if diff_goal > 5.0:
                    desired_keys[3] = True
                elif diff_goal < -5.0:
                    desired_keys[2] = True
                if abs(diff_goal) <= 13.0 and not prev_fire:
                    want_fire = True
                    thought = "追踪弹发射"
            else:
                thought = "追踪弹绕路"
        elif weapon == "laser":
            thought = "激光瞄准"
            am = me.get("my_aimer") or []
            hit_line = False
            if am and len(am) >= 2:
                for e in enemies:
                    ex, ey = float(e["x"]), float(e["y"])
                    for i in range(len(am) - 1):
                        if dist_pt_seg(ex, ey, am[i][0], am[i][1], am[i + 1][0], am[i + 1][1]) < 0.22 * S:
                            hit_line = True
                            break
                    if hit_line:
                        break
            if hit_line and not prev_fire:
                want_fire = True
                thought = "激光发射"
            elif clear and abs(diff_goal) <= 6.0 and not prev_fire:
                want_fire = True
                thought = "激光发射"
            else:
                if diff_goal > 5.0:
                    desired_keys[3] = True
                elif diff_goal < -5.0:
                    desired_keys[2] = True
                if not clear:
                    thought = "激光绕路"
        elif weapon == "mine":
            thought = "布雷"
            if diff_goal > 5.0:
                desired_keys[3] = True
            elif diff_goal < -5.0:
                desired_keys[2] = True
            if dist > 1.5 * S:
                desired_keys[0] = True
            near_ally = min([math.hypot(float(a["x"]) - mx, float(a["y"]) - my) for a in allies], default=1e9)
            if (int(me.get("mines_left", 0)) > 0 and tick - last_mine_tick >= 12
                    and near_ally > 1.5 * S and not prev_fire):
                want_fire = True
                thought = "布雷"
                last_mine_tick = tick
        else:  # bullet, possibly with el_toro
            # ---- aim solver using sim.trace_bullet over 36 headings ----
            aim_angle = None
            if sim is not None:
                try:
                    sim.load_obs(obs)
                    u = S / 50.0
                    spd = 4.5 * u
                    best_sc = -1e18
                    best_a = None
                    if tick % 3 == 0 or last_aim_angle is None:
                        ks = list(range(36))
                    else:
                        base_k = int(round(goal_ang / 10.0)) % 36
                        ks = set()
                        for off in range(-3, 4):
                            ks.add((base_k + off) % 36)
                        la = int(round(last_aim_angle / 10.0)) % 36
                        for off in (-1, 0, 1):
                            ks.add((la + off) % 36)
                        ks = sorted(ks)
                    for k in ks:
                        a_deg = k * 10.0
                        rad = math.radians(a_deg)
                        dx, dy = math.sin(rad), -math.cos(rad)
                        sx = mx + dx * 0.28125 * S
                        sy = my + dy * 0.28125 * S
                        r = sim.trace_bullet(sx, sy, dx * spd, dy * spd,
                                             owner=my_id, max_ticks=85, ticks_left=250)
                        ht = r.get("hit_tank")
                        if ht is not None:
                            ticks_hit = int(r.get("ticks", 100))
                            if int(ht) == my_id:
                                sc = -2500.0
                            elif int(ht) in ally_ids:
                                sc = -5000.0 - ticks_hit
                            else:
                                sc = 1000.0 - ticks_hit * 1.0
                                if int(ht) == int(target["id"]):
                                    sc += 15.0
                        elif r.get("hit_shield"):
                            sc = -20.0
                        else:
                            sc = -100.0 - abs(norm180(a_deg - goal_ang)) * 0.1
                        if sc > best_sc:
                            best_sc = sc
                            best_a = a_deg
                    if best_sc >= 500.0:
                        aim_angle = best_a
                        last_aim_angle = best_a
                except Exception:
                    sim = None

            el_toro = equip.get("kind") == "el_toro"
            toro_phase = equip.get("phase") if el_toro else None
            if el_toro and toro_phase in ("charge", "running"):
                thought = "蛮牛冲锋"
                desired_keys[0] = True
            elif el_toro and toro_phase == "ready" and abs(diff_goal) <= 13.0 and 0.7 * S < dist < 2.15 * S and clear:
                # simple ally check
                blocked = False
                for a in allies:
                    ax, ay = float(a["x"]), float(a["y"])
                    dx, dy = tx - mx, ty - my
                    ln = max(1e-6, math.hypot(dx, dy))
                    tp = ((ax - mx) * dx + (ay - my) * dy) / (ln * ln)
                    if 0.0 < tp < 1.0 and abs((ax - mx) * dy - (ay - my) * dx) / ln < 0.35 * S:
                        blocked = True
                        break
                if not blocked and not prev_fire:
                    want_fire = True
                    thought = "蛮牛冲锋"
                elif not blocked:
                    desired_keys[0] = True
            elif aim_angle is not None:
                da = norm180(aim_angle - ang)
                if abs(da) <= 6.0:
                    want_fire = not prev_fire
                    thought = "开火"
                else:
                    if da > 0:
                        desired_keys[3] = True
                    else:
                        desired_keys[2] = True
                    thought = "瞄准"
            else:
                # navigate toward target
                thought = "绕路"
                if nav and (not clear or dist > 2.0 * S):
                    try:
                        scell = nav.cell_of(mx, my)
                        gcell = nav.cell_of(tx, ty)
                        nc = nav.next_cell(scell, gcell)
                        if nc is not None and nc != scell:
                            wx, wy = nav.center(nc)
                            wgoal = math.degrees(math.atan2(wx - mx, -(wy - my))) % 360.0
                            wdiff = norm180(wgoal - ang)
                            if wdiff > 4.0:
                                desired_keys[3] = True
                            elif wdiff < -4.0:
                                desired_keys[2] = True
                            if abs(wdiff) < 42.0:
                                desired_keys[0] = True
                            thought = "绕路"
                        else:
                            if diff_goal > 4.0:
                                desired_keys[3] = True
                            elif diff_goal < -4.0:
                                desired_keys[2] = True
                    except Exception:
                        if diff_goal > 4.0:
                            desired_keys[3] = True
                        elif diff_goal < -4.0:
                            desired_keys[2] = True
                else:
                    if diff_goal > 4.0:
                        desired_keys[3] = True
                    elif diff_goal < -4.0:
                        desired_keys[2] = True
                    if abs(diff_goal) < 45.0 and dist > 1.8 * S:
                        desired_keys[0] = True

        # ---------- navigation fallback for special weapons ----------
        if weapon != "bullet" and not want_fire and nav and not clear:
            try:
                scell = nav.cell_of(mx, my)
                gcell = nav.cell_of(tx, ty)
                nc = nav.next_cell(scell, gcell)
                if nc is not None and nc != scell:
                    wx, wy = nav.center(nc)
                    wgoal = math.degrees(math.atan2(wx - mx, -(wy - my))) % 360.0
                    wdiff = norm180(wgoal - ang)
                    if weapon in ("laser", "frag", "homing", "gatling"):
                        desired_keys = [abs(wdiff) < 42.0, False, wdiff < -4.0, wdiff > 4.0]
                    elif weapon == "mine":
                        desired_keys = [abs(wdiff) < 42.0, False, wdiff < -4.0, wdiff > 4.0]
                    if "绕路" not in thought:
                        thought = (thought[:6])
            except Exception:
                pass

        # ---------- anticipate enemy aiming at us ----------
        aimed_at_me = False
        if not want_fire:
            for e in enemies:
                ex, ey = float(e["x"]), float(e["y"])
                ea = float(e.get("angle", 0.0))
                eg = math.degrees(math.atan2(mx - ex, -(my - ey))) % 360.0
                if abs(norm180(eg - ea)) <= 14.0 and los_clear(ex, ey, mx, my, walls):
                    aimed_at_me = True
                    break

        # ---------- safety: never keep forward 2 ticks after firing normal bullet ----------
        if weapon == "bullet" and tick - last_shot_tick <= 2:
            desired_keys[0] = False

        # stuck handling when trying to move toward waypoint
        if desired_keys[0]:
            if last_pos is not None and tick - last_move_check_tick >= 12:
                moved = math.hypot(mx - last_pos[0], my - last_pos[1])
                if moved < 0.12 * S:
                    stuck_ticks += 1
                else:
                    stuck_ticks = 0
                last_pos = (mx, my)
                last_move_check_tick = tick
            elif last_pos is None:
                last_pos = (mx, my)
                last_move_check_tick = tick
        if stuck_ticks >= 2:
            desired_keys = [False, False, False, True]
            desired_keys[1] = True  # right+back
            thought = "脱困"
            if tick % 6 == 0:
                stuck_ticks = 0
                last_pos = (mx, my)
                last_move_check_tick = tick

        desired_mask = (1 if desired_keys[0] else 0) | (2 if desired_keys[1] else 0) | \
                       (4 if desired_keys[2] else 0) | (8 if desired_keys[3] else 0)

        # ---------- dodge planning via sim.probe ----------
        if sim is not None and not me.get("control_locked"):
            try:
                # state already loaded if bullet; otherwise load now
                if weapon != "bullet" or equip.get("kind") == "el_toro":
                    sim.load_obs(obs)
                n_tanks = len(tanks)
                plans = []
                for mask in ACTIONS:
                    row = [0] * n_tanks
                    if 0 <= my_id < n_tanks:
                        row[my_id] = mask
                    plans.append([row] * PLAN_TICKS)
                res = sim.probe(plans, watch=my_id)
                hits = [r.get("hit_tick") for r in res]
                want_idx = ACTIONS.index(desired_mask) if desired_mask in ACTIONS else 0
                chosen_mask = desired_mask
                force_move = False  # v3: rely on probe dodging, keep aim
                if hits[want_idx] is not None or force_move:
                    if aimed_at_me:
                        prio = {0: 0.0, 1: 9.0, 2: 7.0, 4: 2.0, 8: 2.0,
                                5: 8.5, 9: 8.5, 6: 6.0, 10: 6.0}
                    else:
                        prio = {0: 0.0, 1: 10.0, 2: 6.0, 4: 2.0, 8: 2.0,
                                5: 8.0, 9: 8.0, 6: 5.0, 10: 5.0}
                    best_key = None
                    best_mask = 0
                    for i, mask in enumerate(ACTIONS):
                        h = hits[i]
                        if h is None:
                            key = (2, prio.get(mask, 0.0))
                        else:
                            key = (0 if h < PLAN_TICKS else 1, h, prio.get(mask, 0.0))
                        # normalize keys same length
                        if h is None:
                            kk = (2, 0, prio.get(mask, 0.0))
                        else:
                            kk = (1 if h >= PLAN_TICKS else 0, h, prio.get(mask, 0.0))
                        if best_key is None or kk > best_key:
                            best_key = kk
                            best_mask = mask
                    chosen_mask = best_mask
                    if chosen_mask != desired_mask:
                        dodging = True
                        thought = "躲子弹"
                if dodging:
                    desired_keys = [bool(chosen_mask & 1), bool(chosen_mask & 2),
                                    bool(chosen_mask & 4), bool(chosen_mask & 8)]
                    desired_mask = chosen_mask
            except Exception:
                sim = None

        # ---------- fire safety / self bullet latch ----------
        if want_fire and weapon == "bullet":
            # avoid firing if bullet would hit self already checked; avoid if too close wall? trace covered
            pass
        act["forward"] = desired_keys[0]
        act["backward"] = desired_keys[1]
        act["left"] = desired_keys[2]
        act["right"] = desired_keys[3]
        act["fire"] = bool(want_fire)
        if want_fire and weapon == "bullet":
            last_shot_tick = tick
        prev_fire = bool(want_fire)
        act["thought"] = thought[:8]

        say = None
        if my_team is not None:
            if tick == 0:
                say = "我先盯最近的敌人，别站我火线上"
                last_say_tick = tick
            elif dodging and tick - last_say_tick >= 25:
                say = "有子弹飞来，我先躲一下"
                last_say_tick = tick
            elif weapon != "bullet" and weapon != last_say_weapon and tick - last_say_tick >= 5:
                names = {"laser": "激光", "frag": "破片弹", "gatling": "加特林",
                         "homing": "追踪弹", "remote": "遥控弹", "death_ray": "死光",
                         "mine": "地雷"}
                if weapon in names:
                    say = "我拿到" + names[weapon] + "，找机会用"
                    last_say_tick = tick
            elif want_fire and weapon != "bullet" and tick - last_say_tick >= 25:
                say = "我开火了，注意友军别靠太近"
                last_say_tick = tick
            elif dodging is False and not clear and tick - last_say_tick >= 60:
                say = "敌人被墙挡住，我绕过去"
                last_say_tick = tick
        last_say_weapon = weapon
        if say:
            act["say"] = say
        print(json.dumps(act, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
