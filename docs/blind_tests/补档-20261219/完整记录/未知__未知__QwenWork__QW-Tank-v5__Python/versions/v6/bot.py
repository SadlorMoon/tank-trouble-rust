#!/usr/bin/env python3
"""Tank Trouble Pure-4399 Bot v1 — probe-based dodging + ricochet aim scan + weapon handling."""
import json, math, sys, time, random, gc
from sim_client import SimClient

gc.disable()
sim = SimClient()
try:
    sim.rules()
    # warmup
    _warm = {"maze": {"width": 3, "height": 3, "walls": []},
             "tanks": [{"id": 0, "x": 192, "y": 192, "angle": 0},
                       {"id": 1, "x": 320, "y": 320, "angle": 0}]}
    sim.load_obs(_warm)
    sim.trace_bullet_hit(192, 156, 0, -11.5, 0, 60, 250)
    sim.probe([[[1, 0]] * 6, [[0, 0]] * 6], watch=0)
except Exception:
    pass

rng = random.Random(0xC0FFEE)
_seeded = set()

prev_pos = {}        # tank id -> (x, y, angle) last tick
prev_fire = False    # fire key held last tick
last_fire_tick = -99
last_mine_tick = -99
last_say_tick = -99
last_target = None

CANDS = [0x00, 0x01, 0x02, 0x04, 0x08, 0x05, 0x09, 0x06, 0x0A]  # stop,F,B,L,R,FL,FR,BL,BR


def nd(a):
    return (a + 180.0) % 360.0 - 180.0


def uvec(a):
    r = math.radians(a)
    return (math.sin(r), -math.cos(r))


def dist(x1, y1, x2, y2):
    return math.hypot(x2 - x1, y2 - y1)


def pt_seg(px, py, x1, y1, x2, y2):
    dx, dy = x2 - x1, y2 - y1
    L2 = dx * dx + dy * dy
    if L2 <= 1e-9:
        return dist(px, py, x1, y1)
    t = max(0.0, min(1.0, ((px - x1) * dx + (py - y1) * dy) / L2))
    return dist(px, py, x1 + t * dx, y1 + t * dy)


def decide(obs, raw):
    global prev_fire, last_fire_tick, last_mine_tick, last_say_tick, last_target
    out = {"round": obs.get("round"), "tick": obs.get("tick"),
           "forward": False, "backward": False, "left": False, "right": False,
           "fire": False, "thought": ""}
    tick = int(obs.get("tick", 0))
    my_id = int(obs.get("my_id", 0))
    if my_id not in _seeded:
        _seeded.add(my_id)
        rng.seed(0xC0FFEE + my_id * 7919)
    tanks = obs.get("tanks") or []
    me_t = None
    my_idx = -1
    for i, t in enumerate(tanks):
        if int(t.get("id", -1)) == my_id:
            me_t = t
            my_idx = i
            break
    me = dict(me_t or {})
    me.update(obs.get("me") or {})
    if not me.get("alive"):
        prev_fire = False
        return out

    maze = obs.get("maze") or {}
    S = float(maze.get("scale", 64.0))
    U = S / 50.0
    my_team = me.get("team")
    mx, my = float(me["x"]), float(me["y"])
    ang = float(me.get("angle", 0.0))
    weapon = me.get("weapon", "bullet")

    enemies, mates = [], []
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

    # velocity tracking
    vel = {}
    for t in tanks:
        tid = int(t.get("id", -1))
        pp = prev_pos.get(tid)
        if pp is not None:
            vel[tid] = (t["x"] - pp[0], t["y"] - pp[1])
        prev_pos[tid] = (t["x"], t["y"], t.get("angle", 0.0))

    n_tanks = len(tanks)
    sim.load_obs(raw)

    # ---- weapon-specific overriding states ----
    eq = me.get("equipment")
    eq_kind = eq.get("kind") if eq else None

    # remote missile steering: tank locked, steer missile
    rcm = me.get("my_rc_missile")
    if rcm is not None:
        out["thought"] = "遥控"
        if enemies:
            tgt = min(enemies, key=lambda t: dist(rcm["x"], rcm["y"], t["x"], t["y"]))
            mdir = math.degrees(math.atan2(rcm.get("vx", 0.0), -(rcm.get("vy", 0.0)))) % 360.0
            want = math.degrees(math.atan2(tgt["x"] - rcm["x"], -(tgt["y"] - rcm["y"]))) % 360.0
            d = nd(want - mdir)
            if d > 4:
                out["right"] = True
            elif d < -4:
                out["left"] = True
        return out

    # death ray active: cannot move
    dr = me.get("my_death_ray")
    if dr is not None:
        out["thought"] = "死光"
        return out

    # el toro running/charging: hold forward, steer at enemy
    if eq_kind == "el_toro" and eq.get("phase") in ("charge", "running"):
        out["forward"] = True
        out["thought"] = "蛮牛冲"
        if enemies:
            tgt = min(enemies, key=lambda t: dist(mx, my, t["x"], t["y"]))
            want = math.degrees(math.atan2(tgt["x"] - mx, -(tgt["y"] - my))) % 360.0
            d = nd(want - ang)
            if d > 6:
                out["right"] = True
            elif d < -6:
                out["left"] = True
        return out

    # ---- goal & aim ----
    crates = [c for c in (obs.get("crates") or [])]
    landed = [c for c in crates if c.get("landed")]
    goal = None
    goal_kind = ""
    aim_angle = None
    nearest_enemy = None
    ne_d = 1e18
    for t in enemies:
        d = dist(mx, my, t["x"], t["y"])
        if d < ne_d:
            ne_d = d
            nearest_enemy = t
    if weapon == "bullet" and landed and (nearest_enemy is None or ne_d > 250):
        gc_ = min(landed, key=lambda c: dist(mx, my, c["x"], c["y"]))
        if dist(mx, my, gc_["x"], gc_["y"]) < 420:
            goal = (gc_["x"], gc_["y"])
            goal_kind = "crate"
    elif weapon == "bullet" and landed:
        gc_ = min(landed, key=lambda c: dist(mx, my, c["x"], c["y"]))
        if dist(mx, my, gc_["x"], gc_["y"]) < 200:
            goal = (gc_["x"], gc_["y"])
            goal_kind = "crate"
    if goal is None and nearest_enemy is not None:
        goal_kind = "enemy"
        # keep medium range; FFA with 2+ enemies: keep bigger standoff
        tx, ty = nearest_enemy["x"], nearest_enemy["y"]
        near = 260.0 if (my_team is None and len(enemies) >= 2) else 230.0
        if ne_d > near:
            goal = (tx, ty)
        elif ne_d < 120.0:
            goal = (mx + (mx - tx), my + (my - ty))  # away
        else:
            goal = None
    if goal is None:
        W = float(maze.get("width", 5)) * S
        H = float(maze.get("height", 5)) * S
        goal = (W / 2.0, H / 2.0)
        goal_kind = "center"

    # aim: predicted angle to nearest enemy + ricochet scan
    enemy_ids = set(int(t["id"]) - 0 for t in enemies)
    mate_ids = set(int(t["id"]) for t in mates)
    muzzle = 0.28125 * S
    bspd = 4.5 * U
    rad = math.radians(ang)
    mz_x = mx + math.sin(rad) * muzzle
    mz_y = my - math.cos(rad) * muzzle

    best_fire = False
    if nearest_enemy is not None and weapon in ("bullet", "frag", "gatling"):
        # lead prediction
        tx, ty = nearest_enemy["x"], nearest_enemy["y"]
        evx, evy = vel.get(int(nearest_enemy["id"]), (0.0, 0.0))
        t_lead = min(ne_d / max(bspd, 1e-6), 30.0)
        px, py = tx + evx * t_lead * 0.8, ty + evy * t_lead * 0.8
        pred = math.degrees(math.atan2(px - mx, -(py - my))) % 360.0
        aim_angle = pred
        # ricochet scan (cheaper in big games)
        if ne_d < 480 and n_tanks <= 6:
            step = 15 if n_tanks <= 2 else 30
            best_scan, best_scan_diff = None, 1e9
            for a10 in range(0, 360, step):
                vx, vy = uvec(a10)
                tr = sim.trace_bullet_hit(mz_x, mz_y, vx * bspd, vy * bspd,
                                          owner=my_id, max_ticks=70, ticks_left=250)
                ht = tr.get("hit_tank")
                if ht is not None and int(ht) in enemy_ids:
                    dd = abs(nd(a10 - ang))
                    if dd < best_scan_diff:
                        best_scan_diff = dd
                        best_scan = a10
            if best_scan is not None and (best_scan_diff < 45 or aim_angle is None):
                if ne_d >= 150:
                    aim_angle = best_scan
        # exact-angle fire check
        vx, vy = uvec(ang)
        tr = sim.trace_bullet_hit(mz_x, mz_y, vx * bspd, vy * bspd,
                                  owner=my_id, max_ticks=70, ticks_left=250)
        ht = tr.get("hit_tank")
        exact_hit = ht is not None and int(ht) in enemy_ids
        self_risk = ht is not None and int(ht) == my_id
        clean_shot = (tr.get("bounces") or 0) == 0 and ht is None
        aligned = abs(nd((aim_angle or ang) - ang)) <= 8.0
        slots_free = int(me.get("live_bullets", 0)) < (3 if n_tanks > 2 else 4)
        if slots_free and aligned and not self_risk and (exact_hit or (ne_d < 260 and (tr.get("bounces") or 0) <= 2)):
            best_fire = True
    elif nearest_enemy is not None:
        want = math.degrees(math.atan2(nearest_enemy["x"] - mx, -(nearest_enemy["y"] - my))) % 360.0
        aim_angle = want

    # ---- weapon fire decisions ----
    fire = False
    if weapon == "bullet":
        if eq_kind == "el_toro":
            # fire = charge! Only when enemy close ahead
            if (nearest_enemy is not None and ne_d < 200
                    and abs(nd(math.degrees(math.atan2(nearest_enemy["x"] - mx, -(nearest_enemy["y"] - my))) - ang)) < 35
                    and not prev_fire):
                fire = True
        else:
            fire = best_fire
    elif weapon == "laser":
        if aim_angle is not None and abs(nd(aim_angle - ang)) <= 10.0 and ne_d < 520:
            fire = not prev_fire  # single press (rising edge)
    elif weapon == "frag":
        mf = me.get("my_frag")
        if mf is not None:
            # detonate when near enemy (and no mate near)
            dmin, dmate = 1e18, 1e18
            for t in enemies:
                dmin = min(dmin, dist(mf["x"], mf["y"], t["x"], t["y"]))
            for t in mates:
                dmate = min(dmate, dist(mf["x"], mf["y"], t["x"], t["y"]))
            if dmin < 80 and dmate > 110 and not prev_fire:
                fire = True  # rising edge detonates
        else:
            fire = best_fire
    elif weapon == "gatling":
        g = me.get("gatling") or {}
        if aim_angle is not None and abs(nd(aim_angle - ang)) <= 14.0 and ne_d < 400:
            fire = True  # hold
    elif weapon == "homing":
        if aim_angle is not None and abs(nd(aim_angle - ang)) <= 30.0 and ne_d > 50 and not prev_fire:
            fire = True
    elif weapon == "remote":
        if not prev_fire and nearest_enemy is not None and ne_d < 700:
            fire = True
    elif weapon == "death_ray":
        if (aim_angle is not None and abs(nd(aim_angle - ang)) <= 20.0
                and ne_d > 90 and not prev_fire):
            fire = True
    elif weapon == "mine":
        if (nearest_enemy is not None and ne_d < 220
                and int(me.get("mines_left", 0)) > 0
                and tick - last_mine_tick > 25 and not prev_fire):
            fire = True

    if fire and weapon in ("bullet",) and eq_kind != "el_toro":
        last_fire_tick = tick
    if fire and weapon == "mine":
        last_mine_tick = tick

    # ---- movement: probe survival + crude rank + top refinement ----
    t_start = time.monotonic()
    cands = list(CANDS)
    if weapon == "bullet" and fire and tick - last_fire_tick < 2:
        cands = [c for c in cands if not (c & 0x01)] + [0x02]
        cands = list(set(cands)) or [0x02, 0x04, 0x08]
    horizon = 8 if n_tanks <= 6 else 5
    if n_tanks >= 5:
        horizon = 5
    n_refine = 3 if n_tanks <= 2 else (2 if n_tanks <= 4 else 0)
    results = []
    # incoming threat detection: bullets that will hit stationary me within 25 ticks
    incoming = 0
    try:
        for b in (obs.get("bullets") or []):
            if dist(mx, my, b["x"], b["y"]) > 400:
                continue
            tl = b.get("ticks_left") or 250
            tr = sim.trace_bullet_hit(b["x"], b["y"], b.get("vx", 0.0), b.get("vy", 0.0),
                                      owner=b.get("owner", -1), max_ticks=25, ticks_left=tl)
            if tr.get("hit_tank") == my_id:
                incoming += 1
    except Exception:
        pass
    try:
        # Phase 1: exact survival via probe (single call)
        plans = []
        for keys in cands:
            row = [0] * n_tanks
            row[my_idx] = keys
            plans.append([row] * horizon)
        pres = sim.probe(plans, watch=my_id)
        # Phase 2: crude geometric ranking
        crude = []
        bnow = [(b["x"], b["y"], b.get("vx", 0.0), b.get("vy", 0.0))
                for b in (obs.get("bullets") or [])]
        bnow += [(p["x"], p["y"], p.get("vx", 0.0), p.get("vy", 0.0))
                 for p in (obs.get("projectiles") or [])]
        for i, keys in enumerate(cands):
            hit_tick = pres[i].get("hit_tick")
            if hit_tick is not None:
                crude.append((-1e6 + hit_tick * 100.0, keys, i))
                continue
            f = 4.0 if (keys & 0x01) else 0.0
            bk = 2.5 if (keys & 0x02) else 0.0
            v = (f - bk) * U
            dturn = (10.0 if (keys & 0x08) else 0.0) - (10.0 if (keys & 0x04) else 0.0)
            a_mid = ang + dturn * horizon * 0.5
            fx = mx + math.sin(math.radians(a_mid)) * v * horizon
            fy = my - math.cos(math.radians(a_mid)) * v * horizon
            fa = ang + dturn * horizon
            score = (2.0 + 1.5 * incoming) * min(min([dist(fx, fy, bx + bvx * horizon, by + bvy * horizon)
                                   for (bx, by, bvx, bvy) in bnow] or [1e18]), 150.0)
            if goal is not None:
                score += 1.3 * (dist(mx, my, goal[0], goal[1]) - dist(fx, fy, goal[0], goal[1]))
            if aim_angle is not None and enemies:
                score -= 1.0 * abs(nd(aim_angle - fa))
            for e in enemies:
                ev = uvec(float(e.get("angle", 0.0)))
                rx, ry = fx - e["x"], fy - e["y"]
                fwd = rx * ev[0] + ry * ev[1]
                perp = abs(rx * -ev[1] + ry * ev[0])
                w = 550.0 if e.get("weapon") in ("laser", "gatling", "death_ray") else 340.0
                pw = 42.0 if e.get("weapon") in ("laser", "gatling", "death_ray") else 34.0
                if 0 < fwd < w and perp < pw:
                    score -= 220.0 * (1 - perp / pw) * (1 - fwd / w)
            score += rng.random() * 2.0
            if any(dist(mx, my, e["x"], e["y"]) < 400 for e in enemies):
                moved = abs(v) * horizon
                score += 0.0  # crude: approx motion
                score += (14.0 if moved > 5 else -25.0)
            crude.append((score, keys, i))
        crude.sort(key=lambda r: -r[0])
        # Phase 3: exact scoring for top-3 alive candidates
        refined = 0
        sim.save_slot(0)
        row_base = [0] * n_tanks
        for (cscore, keys, i) in crude[:n_refine]:
            if refined >= n_refine or (time.monotonic() - t_start) > 0.012:
                break
            row = list(row_base)
            row[my_idx] = keys
            sim.restore_slot(0)
            st = sim.step_n(row, horizon)
            hits = st.get("hits") or []
            if any(int(h.get("victim", -1)) == my_id for h in hits):
                continue
            mt = None
            for t in (st.get("tanks") or []):
                if int(t.get("id", -1)) == my_id:
                    mt = t
                    break
            if mt is None:
                continue
            fx, fy = float(mt["x"]), float(mt["y"])
            fang = float(mt.get("angle", 0.0))
            db = 1e18
            for b in (st.get("bullets") or []):
                db = min(db, dist(fx, fy, b["x"], b["y"]))
            for p in (st.get("projectiles") or []):
                db = min(db, dist(fx, fy, p["x"], p["y"]))
            for b in (st.get("bullets") or []):
                if b.get("owner") == my_id:
                    dmy = dist(fx, fy, b["x"], b["y"])
                    if dmy < 170:
                        # extra weight if in the bullet's forward cone
                        bvx, bvy = b.get("vx", 0.0), b.get("vy", 0.0)
                        bl = math.hypot(bvx, bvy) or 1.0
                        relx, rely = fx - b["x"], fy - b["y"]
                        along = (relx * bvx + rely * bvy) / bl
                        perp = abs(relx * -bvy + rely * bvx) / bl
                        cone = 1.6 if (0 < along < 120 and perp < 45) else 1.0
                        score -= cone * 220.0 * (1 - dmy / 170.0)
            score = (2.5 + 1.5 * incoming) * min(db, 160.0)
            if goal is not None:
                score += 1.4 * (dist(mx, my, goal[0], goal[1]) - dist(fx, fy, goal[0], goal[1]))
            if aim_angle is not None and enemies:
                score -= 1.1 * abs(nd(aim_angle - fang))
            for e in enemies:
                ev = uvec(float(e.get("angle", 0.0)))
                rx, ry = fx - e["x"], fy - e["y"]
                fwd = rx * ev[0] + ry * ev[1]
                perp = abs(rx * -ev[1] + ry * ev[0])
                w = 550.0 if e.get("weapon") in ("laser", "gatling", "death_ray") else 340.0
                pw = 42.0 if e.get("weapon") in ("laser", "gatling", "death_ray") else 34.0
                if 0 < fwd < w and perp < pw:
                    score -= 220.0 * (1 - perp / pw) * (1 - fwd / w)
            for m in (obs.get("mines") or []):
                dm = dist(fx, fy, m["x"], m["y"])
                if dm < 75:
                    score -= 260.0 * (1 - dm / 75.0)
            for lz in (obs.get("lasers") or []):
                pts = lz.get("points") or []
                for k in range(len(pts) - 1):
                    dl = pt_seg(fx, fy, pts[k][0], pts[k][1], pts[k + 1][0], pts[k + 1][1])
                    if dl < 30:
                        score -= 240.0 * (1 - dl / 30.0)
            for drr in (obs.get("death_rays") or []):
                o = drr.get("origin")
                e2 = drr.get("end")
                if o and e2 and drr.get("phase") == "firing":
                    dl = pt_seg(fx, fy, o[0], o[1], e2[0], e2[1])
                    if dl < 50:
                        score -= 900.0 * (1 - dl / 50.0)
            score += 6.0 * min(dist(mx, my, fx, fy), 40.0)
            if enemies and dist(mx, my, fx, fy) < 5.0 and any(dist(mx, my, e["x"], e["y"]) < 400 for e in enemies):
                score -= 30.0
            results.append((score + 50.0, keys))  # refinement bonus
            refined += 1
        for (cscore, keys, i) in crude:
            if not any(r[1] == keys for r in results):
                results.append((cscore, keys))
    except Exception:
        results = [(0.0, 0x01)]

    if results:
        results.sort(key=lambda r: -r[0])
        bk = results[0][1]
        out["forward"] = bool(bk & 0x01)
        out["backward"] = bool(bk & 0x02)
        out["left"] = bool(bk & 0x04)
        out["right"] = bool(bk & 0x08)

    out["fire"] = fire

    # aftermath: no enemies -> pure survival, don't fire
    if obs.get("phase") == "aftermath" and not enemies:
        out["fire"] = False
        out["thought"] = "守"

    # thought + say
    if tick % 5 == 0:
        if weapon != "bullet":
            out["thought"] = {"laser": "激光", "frag": "破片", "gatling": "加特林",
                              "homing": "追踪", "remote": "遥控", "death_ray": "死光",
                              "mine": "布雷"}.get(weapon, "")
        elif goal_kind == "crate":
            out["thought"] = "捡箱"
        elif fire:
            out["thought"] = "开火"
        elif out["forward"] or out["backward"]:
            out["thought"] = "机动"
        else:
            out["thought"] = "瞄准"
    if my_team is not None and tick - last_say_tick >= 5:
        if tick == 0:
            out["say"] = "就位，集火最近敌"
            last_say_tick = tick
        elif nearest_enemy is not None and last_target != nearest_enemy["id"]:
            out["say"] = "打%d" % int(nearest_enemy["id"])
            last_say_tick = tick
            last_target = nearest_enemy["id"]
    prev_fire = fire
    return out


def main():
    global prev_pos, prev_fire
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
        if obs.get("type") != "tick":
            continue
        try:
            act = decide(obs, line)
        except Exception:
            act = {"round": obs.get("round"), "tick": obs.get("tick"),
                   "forward": False, "backward": False, "left": False, "right": False,
                   "fire": False, "thought": ""}
        print(json.dumps(act, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
