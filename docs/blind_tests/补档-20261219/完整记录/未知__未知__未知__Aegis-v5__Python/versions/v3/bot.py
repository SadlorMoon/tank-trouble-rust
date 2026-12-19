#!/usr/bin/env python3
"""Aegis: independent black-box Tank Trouble bot.
Only public TickObservation data and the supplied zero-cheat simulator are used.
"""
import json
import math
import sys
from collections import deque
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
from sim_client import SimClient

F, B, L, R, FIRE = 1, 2, 4, 8, 16
TAU = 360.0


def clamp(v, lo, hi):
    return lo if v < lo else hi if v > hi else v


def angle_to(x0, y0, x1, y1):
    return math.degrees(math.atan2(x1 - x0, -(y1 - y0))) % 360.0


def adiff(goal, angle):
    return (goal - angle + 180.0) % 360.0 - 180.0


def dist(a, b):
    return math.hypot(a["x"] - b["x"], a["y"] - b["y"])


class Navigator:
    def __init__(self):
        self.signature = None
        self.w = self.h = 0
        self.scale = 50.0
        self.adj = []

    def update(self, maze):
        scale = float(maze.get("scale", 50.0) or 50.0)
        w, h = int(maze.get("width", 1)), int(maze.get("height", 1))
        sig = (w, h, round(scale, 4), tuple(tuple(round(float(v), 2) for v in wall)
                                            for wall in maze.get("walls", [])))
        if sig == self.signature:
            return
        self.signature, self.w, self.h, self.scale = sig, w, h, scale
        n = w * h
        edges = [set() for _ in range(n)]
        for y in range(h):
            for x in range(w):
                c = y * w + x
                for dx, dy in ((1, 0), (0, 1)):
                    xx, yy = x + dx, y + dy
                    if xx < w and yy < h:
                        d = yy * w + xx
                        edges[c].add(d)
                        edges[d].add(c)
        # Remove exactly the cell edges represented by public maze wall segments.
        for wall in maze.get("walls", []):
            if len(wall) != 4:
                continue
            x1, y1, x2, y2 = (float(v) / scale for v in wall)
            if abs(x1 - x2) < 0.08:  # vertical grid line
                k = int(round(x1))
                lo, hi = sorted((y1, y2))
                for j in range(max(0, int(math.floor(lo + 0.08))),
                               min(h, int(math.ceil(hi - 0.08)))):
                    if 0 < k < w:
                        a, b = j * w + k - 1, j * w + k
                        edges[a].discard(b)
                        edges[b].discard(a)
            elif abs(y1 - y2) < 0.08:  # horizontal grid line
                k = int(round(y1))
                lo, hi = sorted((x1, x2))
                for i in range(max(0, int(math.floor(lo + 0.08))),
                               min(w, int(math.ceil(hi - 0.08)))):
                    if 0 < k < h:
                        a, b = (k - 1) * w + i, k * w + i
                        edges[a].discard(b)
                        edges[b].discard(a)
        self.adj = [sorted(s) for s in edges]

    def cell(self, p):
        x = clamp(int(float(p["x"]) / self.scale), 0, self.w - 1)
        y = clamp(int(float(p["y"]) / self.scale), 0, self.h - 1)
        return int(y * self.w + x)

    def center(self, c):
        return {"x": (c % self.w + 0.5) * self.scale,
                "y": (c // self.w + 0.5) * self.scale}

    def path(self, start, goal):
        if start == goal:
            return [start]
        q = deque([start])
        prev = {start: -1}
        while q:
            c = q.popleft()
            for d in self.adj[c]:
                if d in prev:
                    continue
                prev[d] = c
                if d == goal:
                    out = [d]
                    while out[-1] != start:
                        out.append(prev[out[-1]])
                    return out[::-1]
                q.append(d)
        return []

    def waypoint(self, me, target):
        start, goal = self.cell(me), self.cell(target)
        path = self.path(start, goal)
        if not path:
            return target, 999
        if len(path) == 1:
            return target, 0
        return self.center(path[1]), len(path) - 1


class Aegis:
    def __init__(self):
        self.sim = SimClient()
        self.rules = self.sim.rules()
        self.nav = Navigator()
        self.round = None
        self.prev_fire = False
        self.last_fire = -1000
        self.post_fire_forward = False
        self.mine_escape_until = -1
        self.own_mines = []
        self.last_say = -1000
        self.last_progress_tick = 0
        self.last_pos = None
        self.unstick_until = -1
        self.unstick_turn = L
        self.focus = None
        self.last_focus_said = None
        self.aim_angle = 0.0
        self.last_sweep = -100
        self.sweep_target = None
        self.thought = ""
        self.last_thought_tick = -100

    def reset_round(self, obs):
        self.round = obs.get("round")
        self.prev_fire = False
        self.last_fire = -1000
        self.post_fire_forward = False
        self.mine_escape_until = -1
        self.own_mines = []
        self.last_say = -1000
        self.last_progress_tick = 0
        self.last_pos = None
        self.unstick_until = -1
        self.focus = None
        self.last_focus_said = None
        self.last_sweep = -100
        self.sweep_target = None

    def action(self, obs, raw):
        tick = int(obs.get("tick", 0))
        if obs.get("round") != self.round:
            self.reset_round(obs)
        tanks = obs.get("tanks") or []
        my_id = int(obs.get("my_id", 0))
        my_idx = next((i for i, t in enumerate(tanks) if int(t.get("id", -1)) == my_id), 0)
        public_me = tanks[my_idx] if tanks else {}
        me = {**public_me, **(obs.get("me") or {})}
        out = {"round": obs.get("round"), "tick": obs.get("tick"),
               "forward": False, "backward": False, "left": False,
               "right": False, "fire": False}
        if not me.get("alive"):
            self.prev_fire = False
            return out
        self.nav.update(obs.get("maze") or {})
        scale = self.nav.scale
        team = me.get("team")
        alive = [t for t in tanks if t.get("alive")]
        enemies = [t for t in alive if int(t.get("id", -1)) != my_id and
                   (team is None or t.get("team") != team)]
        friends = [t for t in alive if int(t.get("id", -1)) != my_id and
                   team is not None and t.get("team") == team]
        for msg in obs.get("team_msgs") or []:
            text = str(msg.get("text", ""))
            if text.startswith("T"):
                try:
                    target_id = int(text[1:].split()[0])
                    if any(int(t.get("id")) == target_id for t in enemies):
                        self.focus = target_id
                except ValueError:
                    pass
        if enemies and (self.focus is None or not any(int(t["id"]) == self.focus for t in enemies)):
            self.focus = int(min(enemies, key=lambda t: dist(me, t))["id"])
        target = next((t for t in enemies if int(t["id"]) == self.focus), None)
        if target is None and enemies:
            target = min(enemies, key=lambda t: dist(me, t))
            self.focus = int(target["id"])
        if team is not None and target is not None and tick - self.last_say >= 5:
            if tick == 0:
                out["say"] = "R ready"
                self.last_say = tick
            elif self.focus != self.last_focus_said or tick - self.last_say >= 45:
                out["say"] = "T%d focus" % self.focus
                self.last_focus_said = self.focus
                self.last_say = tick

        try:
            self.sim.load_obs(raw)
        except Exception:
            pass
        for event in obs.get("events") or []:
            if event.get("kind") == "mine_settled" and int(event.get("owner", -1)) == my_id:
                point = (float(event.get("x", 0.0)), float(event.get("y", 0.0)))
                if all(math.hypot(point[0] - x, point[1] - y) > 1.0 for x, y in self.own_mines):
                    self.own_mines.append(point)

        # Remote control is a separate driving mode: the hull stays still.
        rc = me.get("my_rc_missile")
        if rc:
            if enemies:
                victim = min(enemies, key=lambda t: math.hypot(t["x"] - rc["x"], t["y"] - rc["y"]))
                goal = angle_to(rc["x"], rc["y"], victim["x"], victim["y"])
                d = adiff(goal, float(rc.get("angle", goal)))
                out["left"], out["right"] = d < -3.0, d > 3.0
            self.prev_fire = False
            return self.finish(out, "遥控", tick)

        # Navigation target: useful nearby crates first, otherwise shared enemy focus.
        nav_target = target
        crates = obs.get("crates") or []
        if crates and me.get("weapon", "bullet") == "bullet" and not me.get("equipment"):
            crate = min(crates, key=lambda c: dist(me, c))
            enemy_d = dist(me, target) if target else 1e9
            if dist(me, crate) < min(5.0 * scale, 0.8 * enemy_d):
                nav_target = crate
        if nav_target is None and friends:
            nav_target = friends[0]
        if nav_target is None:
            nav_target = {"x": me["x"], "y": me["y"]}
        waypoint, path_len = self.nav.waypoint(me, nav_target)
        move_goal = angle_to(me["x"], me["y"], waypoint["x"], waypoint["y"])
        move_diff = adiff(move_goal, float(me.get("angle", 0.0)))

        # Stuck detection uses actual observed displacement, not assumed collisions.
        if tick - self.last_progress_tick >= 12:
            if self.last_pos is not None and math.hypot(me["x"] - self.last_pos[0],
                                                        me["y"] - self.last_pos[1]) < 0.07 * scale:
                self.unstick_until = tick + 10
                self.unstick_turn = L if ((my_id + tick // 12) & 1) else R
            self.last_pos = (me["x"], me["y"])
            self.last_progress_tick = tick

        mask = 0
        if tick < self.mine_escape_until:
            mask = F
        elif tick < self.unstick_until:
            mask = B | self.unstick_turn
        elif nav_target is not None and dist(me, waypoint) > 0.10 * scale:
            if abs(move_diff) > 5.0:
                mask |= L if move_diff < 0 else R
            if abs(move_diff) < 48.0:
                mask |= F
            elif abs(move_diff) > 145.0 and path_len > 0:
                mask |= B
        elif target is not None:
            # In the destination cell, face the real target instead of its cell centre.
            d = adiff(angle_to(me["x"], me["y"], target["x"], target["y"]), float(me["angle"]))
            if abs(d) > 5:
                mask = L if d < 0 else R

        # Aim by testing real ricochet paths in every 10-degree direction.
        # Escape and unsticking keep priority over turret alignment.
        if target is not None and tick >= self.unstick_until and tick >= self.mine_escape_until:
            if me.get("weapon") == "gatling":
                self.aim_angle = angle_to(me["x"], me["y"], target["x"], target["y"])
                self.last_sweep = tick
                self.sweep_target = self.focus
            if tick - self.last_sweep >= 3 or self.sweep_target != self.focus:
                best = None
                for k in range(36):
                    a = k * 10.0
                    tr = self.trace(me, a, my_id, 90)
                    hit = tr.get("hit_tank")
                    if hit is None:
                        continue
                    hit_tank = next((t for t in enemies if int(t["id"]) == int(hit)), None)
                    if hit_tank is None:
                        continue
                    score = float(tr.get("ticks", 999)) - (10 if int(hit) == self.focus else 0)
                    score += 0.15 * abs(adiff(a, float(me["angle"])))
                    if best is None or score < best[0]:
                        best = (score, a)
                self.aim_angle = best[1] if best else angle_to(me["x"], me["y"], target["x"], target["y"])
                self.last_sweep = tick
                self.sweep_target = self.focus
            aim_diff = adiff(self.aim_angle, float(me["angle"]))
            # Turning for a shot takes priority over the coarser navigation heading.
            if abs(aim_diff) > 4.0:
                mask = (mask & ~(L | R)) | (L if aim_diff < 0 else R)
            if abs(aim_diff) > 65.0:
                mask &= ~F

        # Existing-projectile survival search. Other tanks are conservatively held still.
        threats = list(obs.get("bullets") or []) + list(obs.get("projectiles") or [])
        nearby_threat = any(math.hypot(p["x"] - me["x"], p["y"] - me["y"]) < 5.0 * scale
                            for p in threats)
        nearby_threat |= any(math.hypot(m["x"] - me["x"], m["y"] - me["y"]) < 1.2 * scale
                             for m in obs.get("mines") or [])
        if nearby_threat and tanks:
            masks = [mask, 0, F, B, L, R, F | L, F | R, B | L, B | R]
            masks += [mask & ~F, (mask & ~(L | R)) | F]
            unique = []
            for m in masks:
                if m not in unique:
                    unique.append(m)
            plans = []
            for candidate in unique:
                row = [0] * len(tanks)
                row[my_idx] = candidate
                plans.append([row] * 18)
            try:
                results = self.sim.probe(plans, watch=my_id)
                best_i, best_score = 0, -1e9
                for i, result in enumerate(results):
                    death = result.get("hit_tick")
                    survival = 40.0 if death is None else float(death)
                    candidate = unique[i]
                    # Prefer the original purposeful plan, then plans turning toward the aim.
                    score = survival * 100.0 - 3.0 * bin(candidate ^ mask).count("1")
                    if candidate & F:
                        score += 0.3
                    if score > best_score:
                        best_i, best_score = i, score
                mask = unique[best_i]
            except Exception:
                pass

        # Post-fire movement is never overridden here: shot_review explicitly tests
        # two held movement ticks, while the survival probe remains free to escape.
        self.post_fire_forward = bool(mask & F) if tick == self.last_fire + 1 else False

        # Remember our own settled mines after they vanish from public observations.
        if tick >= self.mine_escape_until and tick >= self.unstick_until and self.own_mines:
            near = min(self.own_mines, key=lambda p: math.hypot(me["x"] - p[0], me["y"] - p[1]))
            if math.hypot(me["x"] - near[0], me["y"] - near[1]) < 0.72 * scale:
                away = angle_to(near[0], near[1], me["x"], me["y"])
                d = adiff(away, float(me["angle"]))
                mask = F | (L if d < -5 else R if d > 5 else 0)

        out["forward"] = bool(mask & F)
        out["backward"] = bool(mask & B)
        out["left"] = bool(mask & L)
        out["right"] = bool(mask & R)

        weapon = me.get("weapon", "bullet")
        equipment = me.get("equipment") or {}
        fire = False
        thought = "走位" if mask else "瞄准"
        # Aftermath remains lethal: cease firing and spend all effort surviving.
        if obs.get("phase") == "aftermath" or not enemies or tick < self.unstick_until:
            fire = False
            thought = "残局避险" if obs.get("phase") == "aftermath" else "脱困"
        elif weapon == "remote":
            fire = (not self.prev_fire and target is not None and
                    self.shot_review(mask, tanks, my_idx, my_id, enemies, friends, 100))
            thought = "导弹就位"
        elif weapon == "mine":
            close_friend = any(dist(me, f) < 1.2 * scale for f in friends)
            old_mine_close = any(math.hypot(me["x"] - x, me["y"] - y) < 1.5 * scale
                                 for x, y in self.own_mines)
            fire = (not self.prev_fire and int(me.get("mines_left", 0) or 0) > 0 and not close_friend
                    and tick - self.last_fire > 24 and tick >= self.mine_escape_until and not old_mine_close
                    and target is not None and dist(me, target) < 2.2 * scale
                    and self.mine_review(mask, tanks, my_idx, my_id))
            if fire:
                self.mine_escape_until = tick + 25
                out["forward"] = True
                out["backward"] = out["left"] = out["right"] = False
            thought = "布雷撤离"
        elif weapon == "gatling":
            g = me.get("gatling") or {}
            d = abs(adiff(self.aim_angle, float(me["angle"]))) if target else 180
            close_friend = any(self.in_cone(me, f, 20.0, 5.0 * scale) for f in friends)
            engaged = bool(g.get("spinning") or g.get("active") or int(g.get("warmup_left", 0) or 0) > 0)
            fire = target is not None and (d < 22.0 or engaged) and not close_friend
            # Keep the survival probe's movement: clearing forward here can undo an escape.
            thought = "预热" if g.get("warmup_left", 0) else "扫射"
        elif weapon == "frag" and me.get("my_frag"):
            frag = me["my_frag"]
            enemy_close = target is not None and math.hypot(frag["x"] - target["x"], frag["y"] - target["y"]) < 0.85 * scale
            self_far = math.hypot(frag["x"] - me["x"], frag["y"] - me["y"]) > 1.15 * scale
            friends_far = all(math.hypot(frag["x"] - f["x"], frag["y"] - f["y"]) > 1.0 * scale for f in friends)
            fire = not self.prev_fire and enemy_close and self_far and friends_far
            thought = "引爆" if fire else "破片飞行"
        elif weapon == "death_ray":
            if me.get("my_death_ray"):
                out["forward"] = out["backward"] = out["left"] = out["right"] = False
                thought = "死光蓄力"
            else:
                fire = (not self.prev_fire and target is not None and
                        self.shot_review(mask, tanks, my_idx, my_id, enemies, friends, 60))
                thought = "死光锁定"
        elif equipment.get("kind") == "el_toro" and equipment.get("phase") == "ready":
            d = abs(adiff(angle_to(me["x"], me["y"], target["x"], target["y"]), float(me["angle"])))
            fire = (not self.prev_fire and d < 15 and dist(me, target) < 2.5 * scale
                    and not any(dist(me, f) < 1.6 * scale for f in friends)
                    and self.shot_review(mask, tanks, my_idx, my_id, enemies, friends, 40))
            thought = "蛮牛冲锋"
        else:
            # Validate the real post-driving muzzle and all friendly-fire/self-hit outcomes.
            if not self.prev_fire:
                horizon = 100 if weapon == "homing" else 55
                fire = self.shot_review(mask, tanks, my_idx, my_id, enemies, friends, horizon)
                if fire:
                    thought = {"bullet": "反弹射击", "laser": "激光", "frag": "破片弹",
                               "homing": "追踪弹"}.get(weapon, "开火")
        out["fire"] = bool(fire)
        if fire:
            self.last_fire = tick
            self.post_fire_forward = False
        self.prev_fire = bool(fire)
        return self.finish(out, thought, tick)

    def shot_review(self, mask, tanks, my_idx, my_id, enemies, friends, horizon):
        """Compare no-fire and fire branches with identical post-shot movement."""
        first = [0] * len(tanks)
        first[my_idx] = mask
        shooting = list(first)
        shooting[my_idx] = mask | FIRE
        held = [0] * len(tanks)
        held[my_idx] = mask
        rest = [0] * len(tanks)
        tail = [held, held] + [rest] * (horizon - 3)
        try:
            baseline, result = self.sim.probe([[first] + tail, [shooting] + tail], watch=my_id)
        except Exception:
            return False
        # Any predicted own death is a veto, including one caused by an existing projectile.
        if result.get("hit_tick") is not None:
            return False
        enemy_ids = {int(t["id"]) for t in enemies}
        friend_ids = {int(t["id"]) for t in friends}
        old_hits = {(h.get("tick"), h.get("owner"), h.get("victim")) for h in baseline.get("hits") or []}
        good = False
        for hit in result.get("hits") or []:
            victim = int(hit.get("victim", -1))
            owner = int(hit.get("owner", -1))
            signature = (hit.get("tick"), hit.get("owner"), hit.get("victim"))
            if victim in friend_ids or victim == my_id:
                return False
            if signature not in old_hits and owner == my_id and victim in enemy_ids:
                good = True
        return good

    def mine_review(self, mask, tanks, my_idx, my_id):
        """A mine is worthwhile only if a sustained forward escape survives its trigger."""
        rows = []
        for i in range(38):
            row = [0] * len(tanks)
            row[my_idx] = (mask | FIRE) if i == 0 else F
            rows.append(row)
        try:
            result = self.sim.probe([rows], watch=my_id)[0]
            return result.get("hit_tick") is None
        except Exception:
            return False

    def trace(self, me, angle, owner, ticks):
        scale = self.nav.scale
        r = math.radians(angle)
        muzzle = 0.28125 * scale
        speed = 0.09 * scale
        return self.sim.trace_bullet_hit(me["x"] + math.sin(r) * muzzle,
                                         me["y"] - math.cos(r) * muzzle,
                                         math.sin(r) * speed, -math.cos(r) * speed,
                                         owner=owner, max_ticks=ticks, ticks_left=250)

    @staticmethod
    def in_cone(me, other, degrees, radius):
        if dist(me, other) > radius:
            return False
        goal = angle_to(me["x"], me["y"], other["x"], other["y"])
        return abs(adiff(goal, float(me["angle"]))) < degrees

    def finish(self, out, thought, tick):
        if thought != self.thought or tick - self.last_thought_tick >= 45:
            out["thought"] = thought[:8]
            self.thought = thought
            self.last_thought_tick = tick
        return out


def main():
    bot = Aegis()
    # Native library initialization happens before tick zero; tick zero also warms the calls.
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            obs = json.loads(line)
            if obs.get("type") == "end":
                break
            if obs.get("type") != "tick":
                continue
            out = bot.action(obs, line)
        except Exception as exc:
            try:
                obs = json.loads(line)
            except Exception:
                obs = {}
            out = {"round": obs.get("round"), "tick": obs.get("tick"),
                   "forward": False, "backward": False, "left": False,
                   "right": False, "fire": False, "thought": "安全兜底"}
            bot.prev_fire = False
            print("bot recovered: %s" % exc, file=sys.stderr, flush=True)
        print(json.dumps(out, ensure_ascii=False, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    main()
