#!/usr/bin/env python3
"""Tank Trouble (Pure-4399 v4.0) — strong all-mode bot.

Key design decision
-------------------
The SDK's `sim_trace_bullet*` helpers model the *shooter continuing to drive
forward*, so a bullet created at the muzzle is reported as hitting the shooter
itself (the barrel tip sits inside the shooter's hit circle).  That makes the
trace useless for finding targets when shooting along the hull axis.

Therefore this bot uses the simulator's **real** stepper (`sim_step_n`) as the
verification oracle:

* aiming   -> try a few candidate angles, simulate `FIRE + N ticks`, read the
              authoritative `hits` list;
* survival -> simulate the whole key plan and check whether we are still alive;
* movement -> probe candidate key plans and score them on real displacement.

All of that uses only the public TickObservation as input, so the bot stays
inside the fair-vision rules.
"""
from __future__ import annotations

import json
import math
import sys
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

_HERE = Path(__file__).resolve().parent
for _cand in (_HERE, _HERE.parent / "sdk", _HERE.parent.parent / "sdk"):
    if (_cand / "sim_client.py").is_file():
        sys.path.insert(0, str(_cand))
        break

from sim_client import SimClient  # type: ignore
from engine import Maze, ang_diff_to, angle_to_point, dist  # type: ignore

FWD = 1
BWD = 2
LEFT = 4
RIGHT = 8
FIRE = 16

MUZZLE_RATIO = 0.28125
TURN_DEG = 10.0

# Distance (in world units) at which a bullet is considered "arriving".
ARRIVE = 0.0


def _seg_dist(px, py, x0, y0, x1, y1) -> float:
    dx = x1 - x0
    dy = y1 - y0
    if dx == 0 and dy == 0:
        return dist(px, py, x0, y0)
    t = ((px - x0) * dx + (py - y0) * dy) / (dx * dx + dy * dy)
    t = max(0.0, min(1.0, t))
    return dist(px, py, x0 + t * dx, y0 + t * dy)


class Bot:
    def __init__(self) -> None:
        self.sim = SimClient()
        rules = self.sim.rules()
        self.rules = rules
        tank = rules.get("tank", {})
        w = rules.get("weapons", {})
        self.turn_deg = float(tank.get("turn_deg_per_tick", 10.0))
        self.fwd_units = float(tank.get("forward_speed_units", 4.0))
        self.bwd_units = float(tank.get("reverse_speed_units", 2.5))
        self.bullet_speed = float(w["bullet"]["speed_units"])
        self.bullet_life = int(w["bullet"]["lifetime_ticks"])
        self.max_bullets = int(tank.get("default_max_bullets", 5))
        self.death_ray_warm = int(w["death_ray"]["warmup_ticks"])
        self.death_ray_active = int(w["death_ray"]["active_ticks"])

        self.my_id = 0
        self.tick = 0
        self.round = 1
        self.scale = 64.0
        self.fire_tick = -999
        self.prev_fire = False
        self.last_say_tick = -99
        self.aim_plan: List[int] = []
        self.aim_target: Optional[int] = None
        self.aim_until = -1
        self.frag_target: Optional[int] = None
        self.shot_cache: Dict[int, Tuple[float, int]] = {}

    # ------------------------------------------------------------------
    def emit(self, obs, keys, thought="", say=""):
        if keys & FIRE:
            self.fire_tick = self.tick
        out = {
            "round": obs.get("round"),
            "tick": obs.get("tick"),
            "forward": bool(keys & FWD),
            "backward": bool(keys & BWD),
            "left": bool(keys & LEFT),
            "right": bool(keys & RIGHT),
            "fire": bool(keys & FIRE),
        }
        if thought:
            out["thought"] = thought[:8]
        if say:
            out["say"] = say[:64]
        sys.stdout.write(json.dumps(out, ensure_ascii=False) + "\n")
        sys.stdout.flush()

    # ------------------------------------------------------------------
    def my_tank(self, obs) -> Dict[str, Any]:
        me = dict(obs.get("me") or {})
        for t in obs.get("tanks") or []:
            if int(t.get("id", -1)) == self.my_id:
                me["x"] = t.get("x", me.get("x"))
                me["y"] = t.get("y", me.get("y"))
                me["angle"] = t.get("angle", me.get("angle"))
                me["alive"] = t.get("alive", me.get("alive"))
                me["weapon"] = t.get("weapon", me.get("weapon"))
                me["equipment"] = t.get("equipment", me.get("equipment"))
                me["team"] = t.get("team", me.get("team"))
                me["live_bullets"] = t.get("live_bullets", me.get("live_bullets"))
                me["tank_scale"] = t.get("tank_scale", me.get("tank_scale"))
                break
        return me

    def enemies(self, obs, me):
        my_team = me.get("team")
        out = []
        for t in obs.get("tanks") or []:
            if not t.get("alive") or int(t.get("id", -1)) == self.my_id:
                continue
            tt = t.get("team")
            if my_team is not None and tt is not None and tt == my_team:
                continue
            out.append(t)
        return out

    def mates(self, obs, me):
        my_team = me.get("team")
        if my_team is None:
            return []
        return [t for t in (obs.get("tanks") or [])
                if t.get("alive") and int(t.get("id", -1)) != self.my_id
                and t.get("team") is not None and t.get("team") == my_team]

    # ------------------------------------------------------------------
    # simulator plumbing
    # ------------------------------------------------------------------
    def n_tanks(self, obs) -> int:
        return max(1, len(obs.get("tanks") or []))

    def my_index(self, obs) -> int:
        tanks = obs.get("tanks") or []
        for i, t in enumerate(tanks):
            if int(t.get("id", -1)) == self.my_id:
                return i
        return 0

    def pack(self, obs, plans: Sequence[Sequence[int]]) -> bytes:
        """Pack several plans (each a list of key masks) for sim_step_n."""
        n = self.n_tanks(obs)
        mi = min(self.my_index(obs), n - 1)
        out = bytearray()
        for p in plans:
            for t in range(len(p)):
                row = bytearray(n)
                row[mi] = p[t] & 0x1F
                out += row
        return bytes(out)

    def run_plan(self, obs, plan: Sequence[int]):
        """Execute a plan with the real engine; return final state (world restored)."""
        try:
            self.sim.save_slot(0)
            st = self.sim.step_n(self.pack(obs, [plan]), len(plan))
            self.sim.restore_slot(0)
            return st
        except Exception:
            return None

    def _solo_obs(self, obs) -> bytes:
        """Observation with enemy projectiles removed, so we can test whether our
        OWN bullet (or a bounce) can kill us."""
        import copy as _copy
        o = _copy.deepcopy(obs)
        o["bullets"] = []
        o["projectiles"] = []
        o["lasers"] = []
        o["death_rays"] = []
        o["aimers"] = []
        o["mines"] = []
        o["events"] = []
        return json.dumps(o, ensure_ascii=False).encode("utf-8")

    def self_hit_test(self, obs, plan: Sequence[int]) -> Optional[bool]:
        """True/False if we survive the plan in an enemy-projectile-free world.

        Used to make sure our own bullet (possibly after a wall bounce) cannot
        come back and kill us.
        """
        try:
            self.sim.load_obs(self._solo_obs(obs))
            self.sim.save_slot(0)
            st = self.sim.step_n(self.pack(obs, [plan]), len(plan))
            self.sim.restore_slot(0)
        except Exception:
            return None
        finally:
            # restore the real world state (load_obs replaced it)
            try:
                self.sim.load_obs(self._real_obs(obs))
            except Exception:
                pass
        tanks = st.get("tanks") or []
        mi = min(self.my_index(obs), max(0, len(tanks) - 1))
        if mi < len(tanks):
            return bool(tanks[mi].get("alive", True))
        return True

    def plan_result(self, obs, plan: Sequence[int]) -> Optional[Dict[str, Any]]:
        """Summary of running a plan: my end state, alive flags and hits."""
        st = self.run_plan(obs, plan)
        if not st:
            return None
        tanks = st.get("tanks") or []
        mi = min(self.my_index(obs), max(0, len(tanks) - 1))
        me_end = tanks[mi] if mi < len(tanks) else {}
        alive = {int(t.get("id", -1)): bool(t.get("alive", True)) for t in tanks}
        hits = st.get("hits") or []
        return {"me": me_end, "alive": alive, "hits": hits,
                "x": float(me_end.get("x", 0.0)), "y": float(me_end.get("y", 0.0)),
                "angle": float(me_end.get("angle", 0.0)),
                "alive_me": bool(me_end.get("alive", True))}

    # ------------------------------------------------------------------
    # geometry
    # ------------------------------------------------------------------
    def hull_r(self, me) -> float:
        ts = float(me.get("tank_scale") or (0.55 * self.scale / 100.0))
        return 40.5 * ts * 1.3 + 2.0

    def muzzle(self, me, angle=None):
        a = float(me.get("angle", 0.0)) if angle is None else angle
        r = math.radians(a)
        m = MUZZLE_RATIO * self.scale
        return me["x"] + math.sin(r) * m, me["y"] - math.cos(r) * m

    # ------------------------------------------------------------------
    # threats
    # ------------------------------------------------------------------
    def bullet_threat(self, obs, me):
        mx, my = me["x"], me["y"]
        best = None
        for b in obs.get("bullets") or []:
            if int(b.get("owner", -1)) == self.my_id:
                continue
            vx = float(b.get("vx", 0.0))
            vy = float(b.get("vy", 0.0))
            sp = math.hypot(vx, vy)
            if sp <= 1e-6:
                continue
            dx, dy = vx / sp, vy / sp
            px = float(b.get("x", 0.0)) - mx
            py = float(b.get("y", 0.0)) - my
            t = px * dx + py * dy
            if t < 0:
                continue
            perp = math.hypot(px - dx * t, py - dy * t)
            if perp > self.hull_r(me):
                continue
            eta = t / sp
            if eta > 50:
                continue
            if best is None or eta < best[0]:
                best = (eta, "bullet", (dx, dy))
        for p in obs.get("projectiles") or []:
            if int(p.get("owner", -1)) == self.my_id:
                continue
            px = float(p.get("x", 0.0))
            py = float(p.get("y", 0.0))
            vx = float(p.get("vx", 0.0))
            vy = float(p.get("vy", 0.0))
            sp = math.hypot(vx, vy)
            if sp <= 1e-6:
                continue
            dx, dy = vx / sp, vy / sp
            qx, qy = px - mx, py - my
            t = qx * dx + qy * dy
            if t < 0:
                continue
            perp = math.hypot(qx - dx * t, qy - dy * t)
            if perp > self.hull_r(me) + 6:
                continue
            eta = t / sp
            if eta > 40:
                continue
            if best is None or eta < best[0]:
                best = (eta, "proj", (dx, dy))
        for mn in obs.get("mines") or []:
            if int(mn.get("owner", -1)) == self.my_id:
                continue
            tr = float(mn.get("trigger_radius", 6.25)) * self.scale / 50.0
            d = dist(float(mn.get("x", 0.0)), float(mn.get("y", 0.0)), mx, my)
            if d < tr + self.hull_r(me):
                if best is None or d < best[0]:
                    best = (d, "mine", (mx - float(mn.get("x", 0.0)), my - float(mn.get("y", 0.0))))
        return best

    def beam_dir(self, obs, me):
        def cross(pts, pad):
            for i in range(len(pts) - 1):
                if _seg_dist(me["x"], me["y"], pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1]) <= self.hull_r(me) + pad:
                    return True
            return False
        for key in ("lasers", "aimers"):
            for l in obs.get(key) or []:
                if int(l.get("owner", -1)) == self.my_id:
                    continue
                pts = l.get("points") or []
                if len(pts) >= 2 and cross(pts, 2.0):
                    dx = pts[-1][0] - pts[0][0]
                    dy = pts[-1][1] - pts[0][1]
                    return (-dy, dx)
        for dr in obs.get("death_rays") or []:
            if int(dr.get("owner", -1)) == self.my_id:
                continue
            org = dr.get("origin") or [0, 0]
            end = dr.get("end") or org
            if _seg_dist(me["x"], me["y"], org[0], org[1], end[0], end[1]) <= self.hull_r(me) + 4:
                return (me["x"] - org[0], me["y"] - org[1])
        return None

    # ------------------------------------------------------------------
    # navigation (probe-driven)
    # ------------------------------------------------------------------
    def nav_keys(self, obs, me, goal: Tuple[float, float], maze: Optional[Maze] = None,
                 want_angle: Optional[float] = None, horizon: int = 5) -> int:
        """Move toward `goal`.

        Uses the maze grid (BFS) to pick a waypoint when a wall is in the way,
        and the real simulator to score candidate plans, so corners and wall
        slides are handled by the engine itself.
        """
        gx, gy = goal
        d0 = dist(me["x"], me["y"], gx, gy)
        if d0 < self.scale * 0.12:
            return 0

        # --- pick a navigation waypoint via the maze graph ---
        nav_goal = (gx, gy)
        if maze is not None and not maze.line_of_sight(me["x"], me["y"], gx, gy):
            my_cell = maze.cell_of(me["x"], me["y"])
            goal_cell = maze.cell_of(gx, gy)
            if my_cell != goal_cell:
                step = maze.path_step(my_cell, goal_cell)
                if step is not None:
                    nav_goal = maze.cell_center(*step)

        plans: List[List[int]] = []
        for a in (FWD, FWD | LEFT, FWD | RIGHT, LEFT, RIGHT, BWD, BWD | LEFT, BWD | RIGHT, 0):
            plans.append([a] * horizon)
        for turn in (LEFT, RIGHT):
            for a in (FWD, FWD | LEFT, FWD | RIGHT, 0):
                h = max(1, horizon // 2)
                plans.append([turn] * h + [a] * (horizon - h))
        if want_angle is not None:
            d = ang_diff_to(want_angle, float(me.get("angle", 0.0)))
            if abs(d) > 6:
                turn = LEFT if d < 0 else RIGHT
                n = int(min(horizon - 1, max(1, round(abs(d) / self.turn_deg))))
                plans.append([turn] * n + [0] * (horizon - n))
                plans.append([turn] * n + [FWD] * (horizon - n))

        best_keys = 0
        best_score = -1e18
        for p in plans:
            res = self.plan_result(obs, p)
            if res is None:
                continue
            d1 = dist(res["x"], res["y"], nav_goal[0], nav_goal[1])
            score = (d0 - d1) * 4.0
            # secondary: getting closer to the real goal as well
            score += (d0 - dist(res["x"], res["y"], gx, gy)) * 0.8
            if not res["alive_me"]:
                score -= 5000.0
            score -= abs(ang_diff_to(angle_to_point(res["x"], res["y"], nav_goal[0], nav_goal[1]), res["angle"])) * 0.1
            if score > best_score:
                best_score = score
                best_keys = p[0]

        # --- stuck detector: if we barely moved, try to back out and re-aim ---
        res = self.plan_result(obs, [best_keys] * horizon)
        if res is not None and dist(me["x"], me["y"], res["x"], res["y"]) < 0.8:
            cur = float(me.get("angle", 0.0))
            goal_ang = angle_to_point(me["x"], me["y"], nav_goal[0], nav_goal[1])
            d = ang_diff_to(goal_ang, cur)
            # turn away from the wall and drive backwards
            turn = RIGHT if d > 0 else LEFT
            alt = (BWD | turn)
            res2 = self.plan_result(obs, [alt] * horizon)
            if res2 is not None:
                moved2 = dist(me["x"], me["y"], res2["x"], res2["y"])
                moved = dist(me["x"], me["y"], res["x"], res["y"])
                if moved2 > moved + 0.4:
                    return alt
            # last resort: turn in place
            return turn
        return best_keys

    # ------------------------------------------------------------------
    # aiming / shooting
    # ------------------------------------------------------------------
    def shoot_plan(self, obs, me, target) -> Optional[List[int]]:
        """Build a plan that rotates to the target, fires and is verified safe.

        Returns the plan (list of key masks) or None.
        """
        tid = int(target.get("id", -1))
        geo = angle_to_point(me["x"], me["y"], float(target["x"]), float(target["y"]))
        cur = float(me.get("angle", 0.0))
        d = ang_diff_to(geo, cur)
        # lead the target: aim where it will be when the bullet arrives
        sp = self.bullet_speed * self.scale / 50.0
        dd = dist(me["x"], me["y"], float(target["x"]), float(target["y"]))
        flight = dd / max(1e-6, sp)
        lead_x = float(target["x"]) + math.sin(math.radians(float(target.get("angle", 0.0)))) * self.fwd_units * flight
        lead_y = float(target["y"]) - math.cos(math.radians(float(target.get("angle", 0.0)))) * self.fwd_units * flight
        geo_lead = angle_to_point(me["x"], me["y"], lead_x, lead_y)
        # number of ticks needed to rotate onto the target
        nrot = int(min(30, max(0, round(abs(d) / self.turn_deg))))
        turn = LEFT if d < 0 else RIGHT
        # candidate plans: rotate then fire, possibly with a small aim refinement
        cands: List[List[int]] = []
        for extra in (0, -2, 2, -4, 4):
            plan = [turn] * nrot
            if extra:
                plan = [turn] * nrot + [turn if extra > 0 else LEFT] * min(abs(extra), 3)
            plan = plan + [FIRE, 0, 0]
            cands.append(plan)
        # straight fire if already aligned
        if abs(d) <= 4:
            cands.append([FIRE, 0, 0])
        # lead-the-target variants (aim slightly ahead of the enemy)
        dl = ang_diff_to(geo_lead, cur)
        nrotl = int(min(30, max(0, round(abs(dl) / self.turn_deg))))
        turnl = LEFT if dl < 0 else RIGHT
        cands.append([turnl] * nrotl + [FIRE, 0, 0])
        best = None
        best_score = -1e18
        for plan in cands:
            # long-horizon self check: our own bullet must not come back
            long_plan = list(plan) + [0] * 26
            safe = self.self_hit_test(obs, long_plan)
            if safe is False:
                continue
            res = self.plan_result(obs, plan)
            if res is None:
                continue
            killed = False
            hit_other = False
            for h in res["hits"]:
                victim = int(h.get("victim", -1))
                owner = int(h.get("owner", -1))
                if owner != self.my_id:
                    continue
                if victim == tid:
                    killed = True
                elif victim != self.my_id:
                    hit_other = True
            if not res["alive_me"]:
                score = -1000.0
            else:
                score = 60.0 if killed else 0.0
                if hit_other:
                    score += 30.0
                score -= len(plan) * 0.6
            if score > best_score:
                best_score = score
                best = plan
        if best is None:
            return None
        if best_score <= 0:
            # no confirmed hit, but the plan is still safe: fire at the aligned
            # angle anyway (moving targets often do get hit).
            geo = angle_to_point(me["x"], me["y"], float(target["x"]), float(target["y"]))
            d = ang_diff_to(geo, float(me.get("angle", 0.0)))
            if abs(d) > 14:
                return None
            nrot = int(min(30, max(0, round(abs(d) / self.turn_deg))))
            turn = LEFT if d < 0 else RIGHT
            plan = [turn] * nrot + [FIRE, 0, 0]
            safe = self.self_hit_test(obs, list(plan) + [0] * 26)
            if safe is False:
                return None
            res = self.plan_result(obs, plan)
            if res is None or not res["alive_me"]:
                return None
            # veto friendly fire
            my_team = me.get("team")
            if my_team is not None:
                for h in res["hits"]:
                    if int(h.get("owner", -1)) != self.my_id:
                        continue
                    v = int(h.get("victim", -1))
                    for t in obs.get("tanks") or []:
                        if int(t.get("id", -1)) == v and t.get("team") is not None and t.get("team") == my_team:
                            return None
            return plan
        # friendly fire veto: re-check hits against teammates
        res = self.plan_result(obs, best)
        if res:
            my_team = me.get("team")
            if my_team is not None:
                for h in res["hits"]:
                    if int(h.get("owner", -1)) != self.my_id:
                        continue
                    v = int(h.get("victim", -1))
                    for t in obs.get("tanks") or []:
                        if int(t.get("id", -1)) == v and t.get("team") is not None and t.get("team") == my_team:
                            return None
        return best

    def pick_target(self, obs, me, enemies, maze):
        best = None
        best_key = None
        for e in enemies:
            d = dist(me["x"], me["y"], e["x"], e["y"])
            los = maze.line_of_sight(me["x"], me["y"], e["x"], e["y"])
            k = (0 if los else 1, d)
            if best_key is None or k < best_key:
                best_key = k
                best = e
        return best

    # ------------------------------------------------------------------
    # per-weapon behaviour
    # ------------------------------------------------------------------
    def bullet_behaviour(self, obs, me, enemies, maze) -> Tuple[int, str]:
        if not enemies:
            return self.idle(obs, me, maze), "巡场"
        tgt = self.pick_target(obs, me, enemies, maze)
        if tgt is None:
            return 0, "待机"
        # reuse a verified plan while it is still valid
        if self.aim_plan and self.aim_target == int(tgt.get("id", -1)) and self.tick < self.aim_until:
            i = self.tick - (self.aim_until - len(self.aim_plan))
            if 0 <= i < len(self.aim_plan):
                return self.aim_plan[i], "开火"
        plan = self.shoot_plan(obs, me, tgt)
        if plan:
            self.aim_plan = plan
            self.aim_target = int(tgt.get("id", -1))
            self.aim_until = self.tick + len(plan)
            return plan[0], "开火"
        # no shot possible: close the distance (navigating around walls)
        d = dist(me["x"], me["y"], tgt["x"], tgt["y"])
        if d > self.scale * 1.6:
            keys = self.nav_keys(obs, me, (tgt["x"], tgt["y"]), maze)
            return keys, "追击"
        # close: strafe around the target and keep the gun on it
        geo = angle_to_point(me["x"], me["y"], tgt["x"], tgt["y"])
        d2 = ang_diff_to(geo, float(me.get("angle", 0.0)))
        keys = 0
        if d2 > 4:
            keys |= RIGHT
        elif d2 < -4:
            keys |= LEFT
        keys |= FWD if abs(d2) < 45 else 0
        return keys, "追击"

    def idle(self, obs, me, maze) -> int:
        crates = obs.get("crates") or []
        if crates:
            c = min(crates, key=lambda c: dist(me["x"], me["y"], c["x"], c["y"]))
            return self.nav_keys(obs, me, (c["x"], c["y"]), maze)
        s = self.scale
        return self.nav_keys(obs, me, (maze.width * s * 0.5, maze.height * s * 0.5), maze)

    def laser_behaviour(self, obs, me, enemies, maze) -> Tuple[int, str]:
        if not enemies:
            return self.idle(obs, me, maze), "巡场"
        tgt = self.pick_target(obs, me, enemies, maze)
        if tgt is None:
            return 0, "待机"
        geo = angle_to_point(me["x"], me["y"], tgt["x"], tgt["y"])
        d = ang_diff_to(geo, float(me.get("angle", 0.0)))
        keys = 0
        if d > 2:
            keys |= RIGHT
        elif d < -2:
            keys |= LEFT
        if abs(d) < 7:
            keys |= FIRE
        return keys, "激光"

    def gatling_behaviour(self, obs, me, enemies, maze) -> Tuple[int, str]:
        if not enemies:
            return self.idle(obs, me, maze), "巡场"
        tgt = self.pick_target(obs, me, enemies, maze)
        if tgt is None:
            return 0, "待机"
        geo = angle_to_point(me["x"], me["y"], tgt["x"], tgt["y"])
        d = ang_diff_to(geo, float(me.get("angle", 0.0)))
        keys = 0
        if d > 3:
            keys |= RIGHT
        elif d < -3:
            keys |= LEFT
        if abs(d) < 14:
            keys |= FIRE
        return keys, "加特"

    def homing_behaviour(self, obs, me, enemies, maze) -> Tuple[int, str]:
        if not enemies:
            return self.idle(obs, me, maze), "巡场"
        tgt = self.pick_target(obs, me, enemies, maze)
        if tgt is None:
            return 0, "待机"
        geo = angle_to_point(me["x"], me["y"], tgt["x"], tgt["y"])
        d = ang_diff_to(geo, float(me.get("angle", 0.0)))
        keys = 0
        if d > 4:
            keys |= RIGHT
        elif d < -4:
            keys |= LEFT
        if abs(d) < 18:
            keys |= FIRE
        return keys, "追踪"

    def frag_behaviour(self, obs, me, enemies, maze) -> Tuple[int, str]:
        frag = me.get("my_frag")
        if frag:
            fx, fy = float(frag.get("x", 0.0)), float(frag.get("y", 0.0))
            for e in enemies:
                if dist(fx, fy, e["x"], e["y"]) < self.scale * 1.4:
                    return FIRE, "引爆"
            tgt = self.pick_target(obs, me, enemies, maze)
            if tgt:
                return self.nav_keys(obs, me, (tgt["x"], tgt["y"]), maze), "破片"
            return 0, "破片"
        if not enemies:
            return self.idle(obs, me, maze), "巡场"
        tgt = self.pick_target(obs, me, enemies, maze)
        if tgt is None:
            return 0, "待机"
        geo = angle_to_point(me["x"], me["y"], tgt["x"], tgt["y"])
        d = ang_diff_to(geo, float(me.get("angle", 0.0)))
        keys = 0
        if d > 3:
            keys |= RIGHT
        elif d < -3:
            keys |= LEFT
        if abs(d) < 12:
            keys |= FIRE
        return keys, "破片"

    def remote_behaviour(self, obs, me, enemies, maze) -> Tuple[int, str]:
        rc = me.get("my_rc_missile")
        if rc:
            if not enemies:
                return 0, "遥控"
            tgt = min(enemies, key=lambda e: dist(rc.get("x", 0), rc.get("y", 0), e["x"], e["y"]))
            d = ang_diff_to(angle_to_point(float(rc.get("x", 0)), float(rc.get("y", 0)), tgt["x"], tgt["y"]),
                            float(rc.get("angle", 0.0)))
            if d > 2:
                return RIGHT, "遥控"
            if d < -2:
                return LEFT, "遥控"
            return 0, "遥控"
        if not enemies:
            return self.idle(obs, me, maze), "巡场"
        tgt = self.pick_target(obs, me, enemies, maze)
        if tgt is None:
            return 0, "待机"
        geo = angle_to_point(me["x"], me["y"], tgt["x"], tgt["y"])
        d = ang_diff_to(geo, float(me.get("angle", 0.0)))
        keys = 0
        if d > 3:
            keys |= RIGHT
        elif d < -3:
            keys |= LEFT
        if abs(d) < 14:
            keys |= FIRE
        return keys, "遥控"

    def death_ray_behaviour(self, obs, me, enemies, maze) -> Tuple[int, str]:
        if me.get("my_death_ray"):
            return 0, "死光"
        if not enemies:
            return self.idle(obs, me, maze), "巡场"
        tgt = self.pick_target(obs, me, enemies, maze)
        if tgt is None:
            return 0, "待机"
        geo = angle_to_point(me["x"], me["y"], tgt["x"], tgt["y"])
        d = ang_diff_to(geo, float(me.get("angle", 0.0)))
        keys = 0
        if d > 2:
            keys |= RIGHT
        elif d < -2:
            keys |= LEFT
        if abs(d) < 6:
            keys |= FIRE
        return keys, "死光"

    def mine_behaviour(self, obs, me, enemies, maze) -> Tuple[int, str]:
        if not enemies:
            return self.idle(obs, me, maze), "巡场"
        tgt = self.pick_target(obs, me, enemies, maze)
        if tgt is None:
            return 0, "待机"
        d = dist(me["x"], me["y"], tgt["x"], tgt["y"])
        if d < self.scale * 1.6:
            return self.escape(obs, me, maze, (me["x"] - tgt["x"], me["y"] - tgt["y"])), "避敌"
        return self.nav_keys(obs, me, (tgt["x"], tgt["y"]), maze), "布雷"

    def toro_behaviour(self, obs, me, enemies, maze) -> Tuple[int, str]:
        eq = me.get("equipment") or {}
        if eq.get("phase") in ("charge", "running"):
            return 0, "冲锋"
        if not enemies:
            return self.idle(obs, me, maze), "巡场"
        tgt = self.pick_target(obs, me, enemies, maze)
        if tgt is None:
            return 0, "待机"
        geo = angle_to_point(me["x"], me["y"], tgt["x"], tgt["y"])
        d = ang_diff_to(geo, float(me.get("angle", 0.0)))
        keys = 0
        if d > 3:
            keys |= RIGHT
        elif d < -3:
            keys |= LEFT
        if dist(me["x"], me["y"], tgt["x"], tgt["y"]) < self.scale * 3.0 and abs(d) < 25:
            keys |= FIRE
        return keys, "蛮牛"

    # ------------------------------------------------------------------
    def escape(self, obs, me, maze, vec) -> int:
        n = math.hypot(vec[0], vec[1]) or 1.0
        dx, dy = vec[0] / n, vec[1] / n
        desired = math.degrees(math.atan2(dx, -dy)) % 360.0
        d = ang_diff_to(desired, float(me.get("angle", 0.0)))
        keys = 0
        if d > 3:
            keys |= RIGHT
        elif d < -3:
            keys |= LEFT
        keys |= FWD
        if abs(d) > 110:
            keys = (keys & ~FWD) | BWD
        res = self.plan_result(obs, [keys] * 3)
        if res is not None:
            moved = dist(me["x"], me["y"], res["x"], res["y"])
            if moved < 0.6:
                alt = (keys & ~(FWD | BWD)) | (BWD if (keys & FWD) else FWD)
                alt |= LEFT if (keys & RIGHT) else RIGHT
                res2 = self.plan_result(obs, [alt] * 3)
                if res2 is not None and dist(me["x"], me["y"], res2["x"], res2["y"]) > moved:
                    return alt
        return keys

    # ------------------------------------------------------------------
    def think(self, obs) -> Tuple[int, str, str]:
        me = self.my_tank(obs)
        maze_obs = obs.get("maze") or {}
        self.scale = float(maze_obs.get("scale", 64.0))
        maze = Maze(maze_obs)
        if not me.get("alive", False):
            self.aim_plan = []
            return 0, "阵亡", ""
        enemies = self.enemies(obs, me)
        weapon = me.get("weapon", "bullet")
        equip = me.get("equipment") or {}
        eqk = equip.get("kind") if isinstance(equip, dict) else None

        # ---- beam / laser threat ----
        beam = self.beam_dir(obs, me)
        if beam is not None:
            return self.escape(obs, me, maze, beam), "躲光束", ""

        # ---- incoming projectile threat ----
        thr = self.bullet_threat(obs, me)
        if thr is not None:
            eta, kind, vec = thr
            if kind == "mine":
                return self.escape(obs, me, maze, vec), "避雷", ""
            if eta < 20:
                n = math.hypot(vec[0], vec[1]) or 1.0
                perp = (-vec[1] / n, vec[0] / n)
                return self.escape(obs, me, maze, perp), "闪避", ""

        # ---- weapon behaviour ----
        if eqk == "el_toro":
            keys, thought = self.toro_behaviour(obs, me, enemies, maze)
        elif weapon == "bullet":
            keys, thought = self.bullet_behaviour(obs, me, enemies, maze)
        elif weapon == "laser":
            keys, thought = self.laser_behaviour(obs, me, enemies, maze)
        elif weapon == "gatling":
            keys, thought = self.gatling_behaviour(obs, me, enemies, maze)
        elif weapon == "homing":
            keys, thought = self.homing_behaviour(obs, me, enemies, maze)
        elif weapon == "frag":
            keys, thought = self.frag_behaviour(obs, me, enemies, maze)
        elif weapon == "remote":
            keys, thought = self.remote_behaviour(obs, me, enemies, maze)
        elif weapon == "death_ray":
            keys, thought = self.death_ray_behaviour(obs, me, enemies, maze)
        elif weapon == "mine":
            keys, thought = self.mine_behaviour(obs, me, enemies, maze)
        else:
            keys, thought = 0, "待机"

        if keys & FWD and keys & BWD:
            keys &= ~BWD
        if keys & LEFT and keys & RIGHT:
            keys &= ~RIGHT
        # never drive forward right after a normal shot (self-kill rule)
        if weapon == "bullet" and (self.tick - self.fire_tick) <= 2:
            keys &= ~FWD
        return keys, thought, ""


def main() -> None:
    bot = Bot()
    try:
        bot.sim.load_obs(json.dumps({
            "maze": {"width": 3, "height": 3, "scale": 64.0, "walls": []},
            "tanks": [{"id": 0, "x": 96.0, "y": 96.0, "angle": 0.0},
                      {"id": 1, "x": 160.0, "y": 160.0, "angle": 0.0}],
        }).encode("utf-8"))
        bot.sim.step_n(bytes([1, 0]), 2)
    except Exception:
        pass

    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            obs = json.loads(line)
        except Exception:
            continue
        t = obs.get("type")
        if t == "end":
            break
        if t != "tick":
            continue
        bot.my_id = int(obs.get("my_id", 0))
        bot.tick = int(obs.get("tick", 0))
        bot.round = int(obs.get("round", 1))
        keys = 0
        thought = ""
        say = ""
        try:
            bot.sim.load_obs(line.encode("utf-8"))
            keys, thought, say = bot.think(obs)
        except Exception as exc:
            try:
                sys.stderr.write("think error: %r\n" % (exc,))
            except Exception:
                pass
            keys = 0
        bot.emit(obs, keys, thought, say)


if __name__ == "__main__":
    main()
