#!/usr/bin/env python3
"""Tank Trouble 4399 bot: exact-sim shooting solutions + probe-based dodging + BFS navigation."""
import json, math, sys, gc, os
LEAD = os.environ.get('TT_LEAD', '1') == '1'
ECON = float(os.environ.get('TT_ECON', '4'))
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from sim_client import SimClient  # noqa: E402

sim = SimClient()
sim.rules()
gc.disable()
F, B, L, R, FIRE = 1, 2, 4, 8, 16
U = 0.09  # bullet speed in S units per tick (4.5/50)
FW, RV = 0.08, 0.05  # tank forward/reverse speed in S units per tick (4/50, 2.5/50)
MOVES = [0, F, B, L, R, F | L, F | R, B | L, B | R]
HORIZON = 8


def dirv(a):
    r = math.radians(a)
    return math.sin(r), -math.cos(r)


def anorm(a):
    return (a + 180.0) % 360.0 - 180.0


def dist(ax, ay, bx, by):
    return math.hypot(ax - bx, ay - by)


class Nav:
    """Grid BFS on maze walls (cached per maze)."""

    def __init__(self):
        self.key = None
        self.blocked = None
        self.df = None
        self.df_key = None
        self.w = self.h = 0

    def build(self, maze):
        key = (maze["width"], maze["height"], len(maze["walls"]), maze["scale"])
        if key == self.key:
            return
        self.key = key
        self.df_key = None
        S = float(maze["scale"])
        w, h = int(maze["width"]), int(maze["height"])
        self.w, self.h = w, h
        vb, hb = set(), set()
        for x1, y1, x2, y2 in maze["walls"]:
            if abs(x1 - x2) < 1e-6:  # vertical
                i = int(round(x1 / S))
                j0, j1 = sorted((int(round(y1 / S)), int(round(y2 / S))))
                for j in range(max(j0, 0), min(j1, h)):
                    vb.add((i, j))
            elif abs(y1 - y2) < 1e-6:
                j = int(round(y1 / S))
                i0, i1 = sorted((int(round(x1 / S)), int(round(x2 / S))))
                for i in range(max(i0, 0), min(i1, w)):
                    hb.add((i, j))
        self.blocked = (vb, hb)

    def passable(self, c, n):
        vb, hb = self.blocked
        cx, cy = c
        nx, ny = n
        if nx == cx + 1:
            return (nx, cy) not in vb
        if nx == cx - 1:
            return (cx, cy) not in vb
        if ny == cy + 1:
            return (cx, ny) not in hb
        if ny == cy - 1:
            return (cx, cy) not in hb
        return False

    def dist_field(self, tgt):
        w, h = self.w, self.h
        INF = 999
        d = [[INF] * w for _ in range(h)]
        from collections import deque
        q = deque()
        if 0 <= tgt[0] < w and 0 <= tgt[1] < h:
            d[tgt[1]][tgt[0]] = 0
            q.append(tgt)
        while q:
            x, y = q.popleft()
            dd = d[y][x] + 1
            for nx, ny in ((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)):
                if 0 <= nx < w and 0 <= ny < h and d[ny][nx] > dd and self.passable((x, y), (nx, ny)):
                    d[ny][nx] = dd
                    q.append((nx, ny))
        return d


class Bot:
    def __init__(self):
        self.nav = Nav()
        self.prev_fire = False
        self.last_fire_tick = -100
        self.stuck = 0
        self.last_pos = None
        self.say_cd = 0
        self.rc_mode = False
        self.goal_cache = None
        self.last_move = 0
        self.prev_pos = {}
        self.scan_cache = None

    # ---------- helpers ----------
    def run(self):
        out_s = sys.stdout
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
                act = self.decide(obs, line)
            except Exception as e:  # never crash
                act = {"round": obs.get("round"), "tick": obs.get("tick"), "thought": "err"}
            act["round"] = obs.get("round")
            act["tick"] = obs.get("tick")
            out_s.write(json.dumps(act, ensure_ascii=False) + "\n")
            out_s.flush()

    # ---------- main ----------
    def decide(self, obs, raw):
        me = dict(obs.get("me") or {})
        my_id = int(obs.get("my_id", me.get("id", 0)))
        for t in obs.get("tanks") or []:
            if int(t.get("id", -1)) == my_id:
                me.update(t)
                break
        me.update(obs.get("me") or {})
        out = {"forward": False, "backward": False, "left": False, "right": False, "fire": False,
               "thought": ""}
        tick = int(obs.get("tick", 0))
        self.say_cd = max(0, self.say_cd - 1)
        if not me.get("alive"):
            self.prev_fire = False
            return out
        maze = obs["maze"]
        S = float(maze["scale"])
        x, y, ang = float(me["x"]), float(me["y"]), float(me["angle"])
        team = me.get("team")
        tanks = obs.get("tanks") or []
        enemies, mates = [], []
        for t in tanks:
            if not t.get("alive") or int(t["id"]) == my_id:
                continue
            (mates if (team is not None and t.get("team") == team) else enemies).append(t)
        weapon = me.get("weapon", "bullet")
        my_idx = next((i for i, t in enumerate(tanks) if int(t.get("id", -1)) == my_id), 0)
        sim.load_obs(raw)
        n = len(tanks)
        if not n:
            return out

        # stuck detection
        if self.last_pos and dist(self.last_pos[0], self.last_pos[1], x, y) < 0.01 * S:
            self.stuck += 1
        else:
            self.stuck = 0
        self.last_pos = (x, y)
        # enemy velocity estimate (units/tick)
        vel = {}
        for e in enemies:
            pp = self.prev_pos.get(int(e["id"]))
            if pp and tick > pp[2]:
                dt = tick - pp[2]
                vel[int(e["id"])] = ((e["x"] - pp[0]) / dt, (e["y"] - pp[1]) / dt)
        self.prev_pos = {int(t["id"]): (float(t["x"]), float(t["y"]), tick) for t in tanks if t.get("alive")}

        # ---------- navigation goal ----------
        self.nav.build(maze)
        cx, cy = min(int(x / S), self.nav.w - 1), min(int(y / S), self.nav.h - 1)
        target = None
        crates = [c for c in (obs.get("crates") or []) if c.get("landed", True) or True]
        if enemies:
            target = min(enemies, key=lambda t: dist(x, y, t["x"], t["y"]))
        if target is not None:
            tx, ty = float(target["x"]), float(target["y"])
            tcx, tcy = min(int(tx / S), self.nav.w - 1), min(int(ty / S), self.nav.h - 1)
            if (tcx, tcy) == (cx, cy):
                gx, gy = tx, ty
            else:
                if self.nav.df_key != (tcx, tcy):
                    self.nav.df = self.nav.dist_field((tcx, tcy))
                    self.nav.df_key = (tcx, tcy)
                d = self.nav.df
                best, bd = None, d[cy][cx]
                for nx, ny in ((cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)):
                    if 0 <= nx < self.nav.w and 0 <= ny < self.nav.h and self.nav.passable((cx, cy), (nx, ny)) and d[ny][nx] < bd:
                        best, bd = (nx, ny), d[ny][nx]
                if best is None:
                    gx, gy = tx, ty
                else:
                    gx, gy = (best[0] + 0.5) * S, (best[1] + 0.5) * S
        elif crates:
            c = min(crates, key=lambda c: dist(x, y, c["x"], c["y"]))
            gx, gy = float(c["x"]), float(c["y"])
        else:
            gx, gy = x, y
        goal_ang = math.degrees(math.atan2(gx - x, -(gy - y))) % 360.0

        # ---------- shooting ----------
        shoot_ang = None
        shoot_ticks = 999
        fire_ok = False
        want_fire_all = False  # hold fire (gatling)
        etd = min((dist(x, y, e["x"], e["y"]) for e in enemies), default=1e9)
        muzzle = 0.28125 * S
        spd = U * S
        can_shoot = not (me.get("control_locked") or me.get("trigger_latched"))
        eq = me.get("equipment") or {}
        if weapon == "bullet" and eq.get("kind") == "el_toro":
            # el_toro: fire = charge. Use when aligned & close.
            if enemies and can_shoot:
                for e in enemies:
                    a = math.degrees(math.atan2(e["x"] - x, -(e["y"] - y))) % 360.0
                    if abs(anorm(a - ang)) <= 10 and dist(x, y, e["x"], e["y"]) < 3.5 * S:
                        tr = sim.trace_bullet_hit(x + dirv(ang)[0] * muzzle, y + dirv(ang)[1] * muzzle,
                                                  dirv(ang)[0] * spd, dirv(ang)[1] * spd, owner=my_id, max_ticks=40)
                        if tr.get("hit_tank") is not None and int(tr["hit_tank"]) != my_id and \
                                not any(int(t["id"]) == int(tr["hit_tank"]) for t in mates):
                            fire_ok = True
                            shoot_ang = ang
                            break
        elif weapon == "bullet" and int(me.get("live_bullets", 0)) < int(me.get("max_bullets", 5)) and can_shoot:
            best = None
            cached = self.scan_cache if (n >= 5 and (tick % 2 == 1) and self.scan_cache) else None
            if cached:
                best = cached[1]
            for a10 in ([] if cached else range(36)):
                a = a10 * 10.0
                dx, dy = dirv(a)
                tr = sim.trace_bullet_hit(x + dx * muzzle, y + dy * muzzle, dx * spd, dy * spd,
                                          owner=my_id, max_ticks=28)
                ht = tr.get("hit_tank")
                if ht is None or int(ht) == my_id or any(int(t["id"]) == int(ht) for t in mates):
                    continue
                tk = tr.get("ticks", 28)
                if tk > 6 + ECON * (int(me.get("max_bullets", 5)) - int(me.get("live_bullets", 0))):
                    continue
                cost = tk + 0.8 * abs(anorm(a - ang))
                if best is None or cost < best[0]:
                    best = (cost, a, tk)
            if best and n >= 5:
                self.scan_cache = (round(x / 10) + round(y / 10), best)
            if best:
                shoot_ang, shoot_ticks = best[1], best[2]
                if abs(anorm(shoot_ang - ang)) < 5.0:
                    fire_ok = self.verify_lead(obs, enemies, vel, shoot_ang, shoot_ticks, my_id, mates, muzzle, spd)
        elif weapon == "laser" and can_shoot:
            pts = me.get("my_aimer") or []
            if pts and enemies:
                for p in pts:
                    for e in enemies:
                        if dist(p[0], p[1], e["x"], e["y"]) < 0.22 * S:
                            fire_ok = True
                            break
                    if fire_ok:
                        break
                if not fire_ok:
                    for a10 in range(36):
                        pass
        elif weapon == "frag" and can_shoot:
            if enemies and etd < 6 * S:
                best = None
                for a10 in range(36):
                    a = a10 * 10.0
                    dx, dy = dirv(a)
                    tr = sim.trace_bullet_hit(x + dx * muzzle, y + dy * muzzle, dx * spd, dy * spd,
                                              owner=my_id, max_ticks=50)
                    ht = tr.get("hit_tank")
                    if ht is None or int(ht) == my_id or any(int(t["id"]) == int(ht) for t in mates):
                        continue
                    cost = tr.get("ticks", 50) + 0.5 * abs(anorm(a - ang))
                    if best is None or cost < best[0]:
                        best = (cost, a)
                if best and abs(anorm(best[1] - ang)) < 5.0:
                    fire_ok = True
                    shoot_ang = best[1]
        elif weapon == "gatling" and can_shoot:
            if enemies:
                e = min(enemies, key=lambda e: dist(x, y, e["x"], e["y"]))
                a = math.degrees(math.atan2(e["x"] - x, -(e["y"] - y))) % 360.0
                dx, dy = dirv(ang)
                tr = sim.trace_bullet_hit(x + dx * muzzle, y + dy * muzzle, dx * spd, dy * spd,
                                          owner=my_id, max_ticks=40)
                ht = tr.get("hit_tank")
                if abs(anorm(a - ang)) < 25 and (ht is None or (int(ht) != my_id and not any(int(t["id"]) == int(ht) for t in mates))):
                    fire_ok = True
                    want_fire_all = True
                    shoot_ang = a
        elif weapon in ("homing", "remote") and can_shoot:
            if enemies and etd > 1.0 * S:
                e = min(enemies, key=lambda e: dist(x, y, e["x"], e["y"]))
                a = math.degrees(math.atan2(e["x"] - x, -(e["y"] - y))) % 360.0
                if abs(anorm(a - ang)) < 15:
                    fire_ok = True
                    shoot_ang = a
                else:
                    shoot_ang = a
        elif weapon == "death_ray" and can_shoot:
            if enemies:
                e = min(enemies, key=lambda e: dist(x, y, e["x"], e["y"]))
                a = math.degrees(math.atan2(e["x"] - x, -(e["y"] - y))) % 360.0
                if abs(anorm(a - ang)) < 40 and etd < 7 * S:
                    fire_ok = True
                    shoot_ang = a
                else:
                    shoot_ang = a
        elif weapon == "mine" and can_shoot:
            if enemies and etd < 2.5 * S and int(me.get("mines_left", 0)) > 0:
                fire_ok = True

        # frag in flight: detonate near an enemy
        mf = me.get("my_frag")
        if mf:
            for e in enemies:
                if dist(mf["x"], mf["y"], e["x"], e["y"]) < 0.55 * S:
                    fire_ok = True
                    break
            if not fire_ok and not enemies:
                pass
        # remote missile steering
        rc = me.get("my_rc_missile")
        out_rc = None
        if rc:
            out_rc = self.steer_rc(rc, enemies, me, mates)

        # ---------- movement plan via probe ----------
        aim_ang = shoot_ang if shoot_ang is not None else goal_ang
        if fire_ok and shoot_ang is not None:
            aim_ang = shoot_ang
        if self.stuck > 6:
            aim_ang = anorm(goal_ang + 180.0)  # back off
            if self.stuck > 10:
                self.stuck = 0
        fire_now = fire_ok and not self.prev_fire if not want_fire_all else fire_ok
        if fire_now:
            self.last_fire_tick = tick
        recent = (tick - self.last_fire_tick) <= 2
        plans = []
        meta = []
        moves = MOVES if n <= 4 else (MOVES[:7] if n <= 6 else MOVES[:5])
        hor = HORIZON if n <= 4 else (6 if n <= 6 else 5)
        for m in moves:
            if recent and (m & F):
                continue
            for firebit in ((0, FIRE) if (fire_now or want_fire_all) else (0,)):
                if firebit and not (fire_now or want_fire_all):
                    continue
                plan = []
                for t in range(hor):
                    row = [0] * n
                    row[my_idx] = m | (firebit if (t == 0 or want_fire_all) else 0)
                    plan.append(row)
                plans.append(plan)
                meta.append((m, firebit))
        if not plans:
            plans = [[[0] * n for _ in range(hor)]]
            meta = [(0, 0)]
        try:
            res = sim.probe(plans, watch=my_id)
        except Exception:
            res = [{"hit_tick": None} for _ in plans]
        fwd_v, rev_v = FW * S, RV * S
        best, bs = None, -1e9
        for (m, fb), r in zip(meta, res):
            ht = r.get("hit_tick") if r else None
            turn = (10.0 if (m & R) else 0.0) - (10.0 if (m & L) else 0.0)
            end_ang = ang + turn * hor
            mid_ang = ang + turn * hor / 2.0
            dx, dy = dirv(mid_ang)
            v = 0.0
            if (m & F) and (m & B):
                v = fwd_v - rev_v
            elif m & F:
                v = fwd_v
            elif m & B:
                v = -rev_v
            ex, ey = x + dx * v * hor, y + dy * v * hor
            if ht is not None:
                sc = -500.0 + float(ht) * 5.0
            else:
                gdx, gdy = gx - ex, gy - ey
                gl = math.hypot(gdx, gdy) or 1.0
                prog = ((ex - x) * gdx + (ey - y) * gdy) / gl / S
                align = 1.0 - abs(anorm(aim_ang - end_ang)) / 180.0
                danger = 0.0
                for e in enemies[:2]:
                    if int(e.get("live_bullets", 0)) <= 0 and e.get("weapon") == "bullet":
                        continue
                    ed = dist(e["x"], e["y"], ex, ey)
                    if ed < 0.6 * S:
                        danger += 2.0
                    ea = math.degrees(math.atan2(ex - e["x"], -(ey - e["y"]))) % 360.0
                    if abs(anorm(ea - float(e.get("angle", 0)))) < 12 and ed < 5 * S:
                        danger += 1.0
                    # incoming special projectiles near end position
                for p in (obs.get("projectiles") or []):
                    if dist(p["x"], p["y"], ex, ey) < 0.9 * S:
                        danger += 1.0
                for p in (obs.get("mines") or []):
                    if dist(p["x"], p["y"], ex, ey) < 0.7 * S:
                        danger += 1.5
                sc = 1.5 * prog + 2.0 * align - 3.0 * danger
                # no ammo (all bullets in flight) or crowded melee: keep distance instead of closing in
                no_ammo = weapon == "bullet" and int(me.get("live_bullets", 0)) >= int(me.get("max_bullets", 5)) and eq.get("kind") != "el_toro"
                crowd = False  # tested: distancing in melee lost 2-4 vs laika, reverted
                if (no_ammo or crowd) and shoot_ang is None and enemies:
                    nd = min(dist(e["x"], e["y"], ex, ey) for e in enemies)
                    if nd < 2.5 * S:
                        sc -= 2.5 * (2.5 * S - nd) / S + 1.5 * prog
                if crowd:
                    sc -= 1.5 * danger
                if fb:
                    sc += 2.0
                if fire_ok and shoot_ang is not None and abs(anorm(shoot_ang - end_ang)) < 5.0:
                    sc += 1.5
                if self.stuck > 6 and (m & B):
                    sc += 1.0
                if m == 0:
                    sc -= 0.3
                if m == self.last_move:
                    sc += 0.5
            if sc > bs:
                bs, best = sc, (m, fb)
        m, fb = best
        self.last_move = m
        out["forward"] = bool(m & F)
        out["backward"] = bool(m & B)
        out["left"] = bool(m & L)
        out["right"] = bool(m & R)
        out["fire"] = bool(fb)
        if out_rc is not None:
            out["forward"] = out["backward"] = False
            out["left"], out["right"], out["fire"] = out_rc
        self.prev_fire = out["fire"]
        # thought
        if out_rc is not None:
            out["thought"] = "遥控"
        elif out["fire"]:
            out["thought"] = {"bullet": "开火", "laser": "激光", "frag": "破片", "gatling": "扫射",
                              "homing": "追踪", "remote": "遥控", "death_ray": "死光", "mine": "布雷"}.get(weapon, "开火")
        elif enemies and shoot_ang is not None:
            out["thought"] = "瞄准"
        elif enemies:
            out["thought"] = "接敌"
        elif crates:
            out["thought"] = "捡箱"
        else:
            out["thought"] = "警戒"
        # team chat
        if team is not None and self.say_cd == 0:
            msg = None
            if tick == 0:
                msg = "go"
            elif enemies and out["fire"]:
                e = min(enemies, key=lambda e: dist(x, y, e["x"], e["y"]))
                msg = "atk %d,%d" % (int(e["x"] / S), int(e["y"] / S))
            elif obs.get("bullets") and any(dist(b["x"], b["y"], x, y) < 2 * S for b in obs["bullets"]):
                msg = "dodge"
            if msg:
                out["say"] = msg
                self.say_cd = 6
        return out

    def verify_lead(self, obs, enemies, vel, shoot_ang, shoot_ticks, my_id, mates, muzzle, spd):
        """Re-check the shot with enemies moved to their predicted positions."""
        if not vel or not LEAD or shoot_ticks < 3:
            return True
        if not any(math.hypot(*v) > 0.004 * muzzle for v in vel.values()):
            return True  # enemies stationary: original trace already exact
        dx, dy = dirv(shoot_ang)
        mod = dict(obs)
        mod["tanks"] = [dict(t) for t in obs.get("tanks", [])]
        moved = False
        for t in mod.get("tanks", []):
            v = vel.get(int(t["id"]))
            if v and t.get("alive"):
                t["x"] = float(t["x"]) + v[0] * shoot_ticks
                t["y"] = float(t["y"]) + v[1] * shoot_ticks
                moved = True
        if not moved:
            return True
        sim.save_slot(0)
        sim.load_obs(json.dumps(mod))
        tr = sim.trace_bullet_hit(float(obs["me"]["x"]) + dx * muzzle, float(obs["me"]["y"]) + dy * muzzle,
                                  dx * spd, dy * spd, owner=my_id, max_ticks=60)
        sim.restore_slot(0)
        ht = tr.get("hit_tank")
        return ht is not None and int(ht) != my_id and not any(int(t["id"]) == int(ht) for t in mates)

    def steer_rc(self, rc, enemies, me, mates):
        """Return (left, right, fire) for steering the remote missile."""
        tgt = None
        if enemies:
            tgt = min(enemies, key=lambda e: dist(rc["x"], rc["y"], e["x"], e["y"]))
        if tgt is None:
            return (False, False, False)
        want = math.degrees(math.atan2(tgt["x"] - rc["x"], -(tgt["y"] - rc["y"]))) % 360.0
        cur = math.degrees(math.atan2(rc.get("vx", 0), -rc.get("vy", 0))) % 360.0
        d = anorm(want - cur)
        # predictive: aim slightly ahead
        return (d < -7, d > 7, False)


if __name__ == "__main__":
    Bot().run()
