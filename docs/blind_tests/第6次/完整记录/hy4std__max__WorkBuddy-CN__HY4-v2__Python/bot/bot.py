#!/usr/bin/env python3
"""v1: simulator-driven tank bot (trace_bullet aiming + probe lookahead safety)."""
import json
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sim_client import SimClient

SIM = None
try:
    SIM = SimClient(os.path.join(os.path.dirname(os.path.abspath(__file__)), "sim.wasm"))
except Exception:
    pass

F, B, L, R, FIRE = 1, 2, 4, 8, 16
MASKS = [0, 1, 2, 4, 8, 5, 9, 16, 17, 20, 24, 21, 25, 6, 10]


def norm(a):
    return (a + 180.0) % 360.0 - 180.0


def ang_to(dx, dy):
    return math.degrees(math.atan2(dx, -dy)) % 360.0


def fallback(obs, me, enemies):
    """Geometric fallback if the simulator is unavailable."""
    e = min(enemies, key=lambda t: math.hypot(t["x"] - me["x"], t["y"] - me["y"]))
    d = norm(ang_to(e["x"] - me["x"], e["y"] - me["y"]) - float(me["angle"]))
    return (F if abs(d) < 45 else 0) | (L if d < -6 else 0) | (R if d > 6 else 0) | (FIRE if abs(d) < 12 else 0)


def decide(obs):
    me = obs.get("me") or {}
    r, t = obs.get("round"), obs.get("tick")
    my_id = int(obs.get("my_id", 0))
    my_team = me.get("team")
    tanks = obs.get("tanks") or []
    maze = obs.get("maze") or {}
    scale = float(maze.get("scale") or 128.0)
    unit = scale / 50.0
    muzzle = 0.28125 * scale
    bspeed = 4.5 * unit
    alive = [x for x in tanks if x.get("alive")]
    others = [x for x in alive if int(x.get("id", -1)) != my_id]
    enemies = [x for x in others if my_team is None or x.get("team") != my_team]
    allies = [x for x in others if x not in enemies]
    enemy_ids = set(int(x["id"]) for x in enemies)
    ally_ids = set(int(x["id"]) for x in allies)
    weapon = me.get("weapon") or "bullet"
    special = weapon != "bullet"

    if not me.get("alive") or not enemies or SIM is None:
        mask = fallback(obs, me, enemies) if me.get("alive") and enemies else 0
        return mask, "待机", None
    # ids are seat indices; sim input rows are indexed by tank id
    n = len(tanks)
    my_i = next((i for i, x in enumerate(tanks) if int(x.get("id", i)) == my_id), 0)

    try:
        SIM.load_obs(obs)
        aim = None
        if not special:
            # Search firing angles by exact bullet tracing with static tanks.
            best, aim = -1e9, None
            px, py = float(me["x"]), float(me["y"])
            base = int(round(float(me["angle"]) / 10.0)) * 10
            e0 = min(enemies, key=lambda x: math.hypot(x["x"] - px, x["y"] - py))
            cands = [(base + k * 10) % 360 for k in range(-5, 6)]
            cands.append(int(round(ang_to(e0["x"] - px, e0["y"] - py) / 10.0)) * 10 % 360)
            cur_score = 0.0
            for a in dict.fromkeys(cands):
                ar = math.radians(a)
                sx, sy = math.sin(ar), -math.cos(ar)
                tr = SIM.trace_bullet(px + muzzle * sx, py + muzzle * sy,
                                      bspeed * sx, bspeed * sy, my_id, 90)
                ht = tr.get("hit_tank")
                sc = 0.0
                if ht in enemy_ids:
                    sc = 260.0 - 3.0 * tr.get("ticks", 90) - 22.0 * tr.get("bounces", 0)
                    if tr.get("hit_shield"):
                        sc -= 90
                elif ht in ally_ids:
                    sc = -160.0
                elif ht == my_id:
                    sc = -100.0
                else:
                    sc = -2.0 * tr.get("bounces", 0)
                if abs(norm(a - float(me["angle"]))) <= 6:
                    cur_score = max(cur_score, sc)
                if sc > best:
                    best, aim = sc, a
            if best < 0:
                aim = None
        else:
            e = min(enemies, key=lambda x: math.hypot(x["x"] - me["x"], x["y"] - me["y"]))
            aim = ang_to(e["x"] - me["x"], e["y"] - me["y"])

        ad = norm((aim if aim is not None else 0) - float(me["angle"]))
        crates = obs.get("crates") or []
        crate_ang = None
        if crates:
            c = min(crates, key=lambda c: math.hypot(c["x"] - me["x"], c["y"] - me["y"]))
            crate_ang = ang_to(c["x"] - me["x"], c["y"] - me["y"])
        cd = norm(crate_ang - float(me["angle"])) if crate_ang is not None else 999.0
        neardist = min(math.hypot(x["x"] - me["x"], x["y"] - me["y"]) for x in enemies)

        # Danger from inbound bullets, to bias retreat / dodging.
        danger = 0
        for b in (obs.get("bullets") or []):
            dx, dy = b["x"] - me["x"], b["y"] - me["y"]
            dist = math.hypot(dx, dy)
            if dist < 6 * unit * 10:
                sp = math.hypot(b.get("vx", 0), b.get("vy", 0)) or 1.0
                if (dx * b.get("vx", 0) + dy * b.get("vy", 0)) / (dist * sp) < -0.75:
                    danger += 1

        aftermath = obs.get("phase") == "aftermath"
        fire_bonus = 0.0 if (special or aftermath) else min(180.0, 0.7 * max(0.0, cur_score))
        H = 40 if special else 30
        modes = (0, 2) if special else (0, 1)
        plans, meta = [], []
        for mask in MASKS:
            m0 = mask
            cont0 = m0 & ~FIRE          # hold movement, release trigger
            for mode in modes:          # 0: stop after first tick, 1/2: hold
                    rows = []
                    for k in range(H):
                        row = [0] * n
                        row[my_i] = m0 if k == 0 else (0 if mode == 0 else cont0 if mode == 1 else m0)
                        for j, x in enumerate(tanks):
                            if j == my_i or not x.get("alive"):
                                continue
                            row[j] = F | (FIRE if k == 0 else 0)
                        rows.append(row)
                    plans.append(rows)
                    meta.append((mask, 1, mode))
        results = SIM.probe(plans, watch=my_i)

        scores = {}
        for (mask, sc_id, mode), res in zip(meta, results):
            s = 0.0
            hit = res.get("hit_tick")
            if hit is not None:
                s -= 2600.0 - 30.0 * min(hit, 40)
            for h in (res.get("hits") or []):
                v = int(h.get("victim", -1))
                o = int(h.get("owner", -1))
                tick = int(h.get("tick", 1))
                if v == my_id:
                    s -= 1800.0
                elif v in enemy_ids:
                    s += (420.0 if o == my_id else 200.0) - 4.0 * tick
                elif v in ally_ids:
                    s -= 520.0
            # Behaviour bias (small vs. survival/kill terms)
            if ad > 6 and (mask & R):
                s += 9
            if ad < -6 and (mask & L):
                s += 9
            if abs(ad) <= 6 and not (mask & (L | R)):
                s += 4
            if crate_ang is not None:
                if cd > 6 and (mask & R):
                    s += 7
                if cd < -6 and (mask & L):
                    s += 7
                if abs(cd) < 25 and (mask & F):
                    s += 9
            if mask & F:
                s += 3 if neardist > 3 * scale else -3
            if mask & B:
                s += (3 if danger else -2)
            if mask & FIRE:
                s += 1 + fire_bonus - (140 if aftermath else 0)
            # scenario reliability: average + worst case
            scores.setdefault(mask, []).append(s)
        bestmask, bestval = 0, -1e18
        for mask, ss in scores.items():
            val = 0.6 * min(ss) + 0.4 * (sum(ss) / len(ss))
            if val > bestval:
                bestval, bestmask = val, mask

        # Special-weapon overrides
        frag = me.get("my_frag")
        rc = me.get("my_rc_missile")
        dr = me.get("my_death_ray")
        if frag and frag.get("can_detonate"):
            fx, fy = float(frag["x"]), float(frag["y"])
            dmin = min(math.hypot(x["x"] - fx, x["y"] - fy) for x in enemies)
            if dmin < 1.1 * scale:
                bestmask = (bestmask & ~F) | FIRE
        if rc:
            tx = min(enemies, key=lambda x: math.hypot(x["x"] - rc["x"], x["y"] - rc["y"]))
            md = norm(ang_to(tx["x"] - rc["x"], tx["y"] - rc["y"]) - float(rc["angle"]))
            bestmask = (bestmask & ~(F | B | FIRE)) | (L if md < -7 else 0) | (R if md > 7 else 0)
        if dr and dr.get("phase") == "charging":
            bestmask = bestmask & ~(F | B | L | R | FIRE)

        # thought / status text for spectators
        if dr and dr.get("phase") == "charging":
            thought = "蓄力死光"
        elif rc:
            thought = "遥控中"
        elif special:
            thought = "特殊武器"
        elif danger:
            thought = "躲子弹"
        elif bestmask & FIRE:
            thought = "开火"
        elif aim is not None and abs(ad) > 15:
            thought = "转向瞄准"
        else:
            thought = "逼近中"
        say = None
        if my_team is not None:
            if t == 0:
                say = "我负责推进，队友别误伤"
            elif danger and (t % 5 == 0):
                say = "有弹飞过来，快躲开"
            elif special and (t % 5 == 0):
                say = "我拿到特殊武器了，我来打"
            elif (t % 25) == 0:
                say = "注意反弹弹，别扎堆"
        return bestmask, thought, say
    except Exception:
        return fallback(obs, me, enemies), "应急", None


prev_fire = False
for line in sys.stdin:
    if not line.strip():
        continue
    try:
        obs = json.loads(line)
        if obs.get("type") == "end":
            break
        mask, thought, say = decide(obs)
        fire = bool(mask & FIRE)
        # avoid the fire-then-forward-two-ticks suicide: sim probe already checks,
        # but never hold fire through a released-then-pressed cycle for specials
        act = {"round": obs.get("round"), "tick": obs.get("tick"),
               "forward": bool(mask & F), "backward": bool(mask & B),
               "left": bool(mask & L), "right": bool(mask & R), "fire": fire,
               "thought": thought}
        if say:
            act["say"] = say
        print(json.dumps(act, ensure_ascii=False), flush=True)
        prev_fire = fire
    except Exception:
        try:
            print(json.dumps({"round": obs.get("round"), "tick": obs.get("tick"),
                              "forward": False, "backward": False, "left": False,
                              "right": False, "fire": False}), flush=True)
        except Exception:
            pass
