#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""钢拳 (Steel Fist) — Pure-4399 Tank Trouble bot (stdlib only).

Strategy:
  1. Never sit still — a moving tank is hard to hit (bullet ≈ tank speed).
  2. Fire often — bullets bounce and live 250 ticks; corridor denial is real.
  3. Lead the target, then verify with a virtual bullet trace.
  4. Dodge early: any enemy bullet that will pass near us is a hard priority.
  5. Close to mid range (≈0.5–2.5 cells) where aim error stays small.
  6. Team: focus-fire calls, short readable chat.
"""
from __future__ import annotations

import json
import math
import sys
import time
from collections import deque

BULLET_U = 4.5
BULLET_LIFE = 250
MUZZLE = 0.28125
SCALE_F = 0.55
HW_PX, HL_PX, TIP_PX = 30.5, 40.5, 55.0
LASER_U = 70.0
DEG = math.pi / 180.0
THOUGHT_CD, SAY_CD = 5, 5


def ang_diff(a, b):
    return (a - b + 180.0) % 360.0 - 180.0


def heading(dx, dy):
    return math.degrees(math.atan2(dx, -dy)) % 360.0


def unit(a):
    r = a * DEG
    return math.sin(r), -math.cos(r)


# ---------------------------------------------------------------------------
class Maze:
    __slots__ = ("w", "h", "S", "ht", "hwall", "vwall", "boxes", "grid", "cs")

    def __init__(self, m: dict):
        self.w = int(m.get("width", 3))
        self.h = int(m.get("height", 3))
        self.S = float(m.get("scale", 128.0))
        self.ht = float(m.get("wall_thickness", 0.0)) * 0.5
        S, w, h = self.S, self.w, self.h
        self.hwall = [[False] * w for _ in range(h + 1)]
        self.vwall = [[False] * h for _ in range(w + 1)]
        for c in range(w):
            self.hwall[0][c] = True
            self.hwall[h][c] = True
        for r in range(h):
            self.vwall[0][r] = True
            self.vwall[w][r] = True
        for seg in (m.get("walls") or []):
            try:
                x1, y1, x2, y2 = (float(v) for v in seg[:4])
            except Exception:
                continue
            if abs(y1 - y2) < 1e-6:
                row = int(round(y1 / S))
                c1 = int(round(min(x1, x2) / S))
                c2 = int(round(max(x1, x2) / S))
                if 0 <= row <= h:
                    for c in range(max(0, c1), min(w, c2)):
                        self.hwall[row][c] = True
            elif abs(x1 - x2) < 1e-6:
                col = int(round(x1 / S))
                r1 = int(round(min(y1, y2) / S))
                r2 = int(round(max(y1, y2) / S))
                if 0 <= col <= w:
                    for r in range(max(0, r1), min(h, r2)):
                        self.vwall[col][r] = True
        self.boxes = []
        for seg in (m.get("walls") or []):
            try:
                x1, y1, x2, y2 = (float(v) for v in seg[:4])
            except Exception:
                continue
            fx1, fy1 = math.floor(x1), math.floor(y1)
            fx2, fy2 = math.floor(x2), math.floor(y2)
            self.boxes.append((min(fx1, fx2) - self.ht, min(fy1, fy2) - self.ht,
                               max(fx1, fx2) + self.ht, max(fy1, fy2) + self.ht))
        W, H, t = w * S, h * S, self.ht
        self.boxes += [(-t, -t, W + t, t), (-t, H - t, W + t, H + t),
                       (-t, -t, t, H + t), (W - t, -t, W + t, H + t)]
        self.cs = max(S * 0.5, 24.0)
        self.grid = {}
        for i, (x1, y1, x2, y2) in enumerate(self.boxes):
            for gx in range(int(x1 // self.cs), int(x2 // self.cs) + 1):
                for gy in range(int(y1 // self.cs), int(y2 // self.cs) + 1):
                    self.grid.setdefault((gx, gy), []).append(i)

    def solid(self, x, y):
        g = self.grid.get((int(x // self.cs), int(y // self.cs)))
        if not g:
            return False
        for i in g:
            x1, y1, x2, y2 = self.boxes[i]
            if x1 <= x <= x2 and y1 <= y <= y2:
                return True
        return False

    def seg_blocked(self, x1, y1, x2, y2):
        """Exact segment-vs-wall-AABB intersection (Liang-Barsky)."""
        if self.solid(x1, y1) or self.solid(x2, y2):
            return True
        dx, dy = x2 - x1, y2 - y1
        if abs(dx) < 1e-12 and abs(dy) < 1e-12:
            return self.solid(x1, y1)
        # check only boxes near the segment's bounding area
        lox, hix = (x1, x2) if x1 <= x2 else (x2, x1)
        loy, hiy = (y1, y2) if y1 <= y2 else (y2, y1)
        gx1, gx2 = int(lox // self.cs), int(hix // self.cs)
        gy1, gy2 = int(loy // self.cs), int(hiy // self.cs)
        seen = set()
        for gx in range(gx1, gx2 + 1):
            for gy in range(gy1, gy2 + 1):
                for i in self.grid.get((gx, gy), ()):
                    if i in seen:
                        continue
                    seen.add(i)
                    bx1, by1, bx2, by2 = self.boxes[i]
                    if self._seg_aabb(x1, y1, dx, dy, bx1, by1, bx2, by2):
                        return True
        return False

    @staticmethod
    def _seg_aabb(x1, y1, dx, dy, bx1, by1, bx2, by2):
        t0, t1 = 0.0, 1.0
        for p, q in ((-dx, x1 - bx1), (dx, bx2 - x1),
                     (-dy, y1 - by1), (dy, by2 - y1)):
            if abs(p) < 1e-12:
                if q < 0:
                    return False
            else:
                r = q / p
                if p < 0:
                    if r > t1:
                        return False
                    if r > t0:
                        t0 = r
                else:
                    if r < t0:
                        return False
                    if r < t1:
                        t1 = r
        return True

    def cell(self, x, y):
        return (max(0, min(self.w - 1, int(x / self.S))),
                max(0, min(self.h - 1, int(y / self.S))))

    def center(self, c, r):
        return (c + 0.5) * self.S, (r + 0.5) * self.S

    def neighbors(self, c, r):
        out = []
        if r > 0 and not self.hwall[r][c]:
            out.append((c, r - 1))
        if r < self.h - 1 and not self.hwall[r + 1][c]:
            out.append((c, r + 1))
        if c > 0 and not self.vwall[c][r]:
            out.append((c - 1, r))
        if c < self.w - 1 and not self.vwall[c + 1][r]:
            out.append((c + 1, r))
        return out

    def step_cell(self, sc, sr, tc, tr):
        if (sc, sr) == (tc, tr):
            return None
        q = deque([(sc, sr)])
        prev = {(sc, sr): None}
        hit = False
        while q:
            c, r = q.popleft()
            if (c, r) == (tc, tr):
                hit = True
                break
            for nb in self.neighbors(c, r):
                if nb not in prev:
                    prev[nb] = (c, r)
                    q.append(nb)
        if not hit:
            return None
        cur = (tc, tr)
        while True:
            p = prev[cur]
            if p is None:
                return None
            if p == (sc, sr):
                return cur
            cur = p


# ---------------------------------------------------------------------------
def bounce_step(maze, x, y, dx, dy):
    nx, ny = x + dx, y + dy
    if not maze.solid(nx, ny):
        return nx, ny, dx, dy, False
    opts = []
    rx, ry = -dx, dy
    if not maze.solid(x + rx, y + ry):
        opts.append((x + rx, y + ry, rx, ry))
    rx, ry = dx, -dy
    if not maze.solid(x + rx, y + ry):
        opts.append((x + rx, y + ry, rx, ry))
    if len(opts) == 1:
        tx, ty, vx, vy = opts[0]
        return tx, ty, vx, vy, True
    rx, ry = -dx, -dy
    if not maze.solid(x + rx, y + ry):
        return x + rx, y + ry, rx, ry, True
    return x, y, -dx, -dy, True


def in_tank(px, py, tx, ty, ang, S):
    sc = SCALE_F * S / 100.0
    hw, hl = HW_PX * sc, HL_PX * sc
    a = ang * DEG
    ca, sa = math.cos(a), math.sin(a)
    dx, dy = px - tx, py - ty
    lx = dx * ca + dy * sa
    ly = -dx * sa + dy * ca
    if abs(lx) <= hw and abs(ly) <= hl:
        return True
    return abs(lx) <= 22.5 * sc and -TIP_PX * sc <= ly <= 22.5 * sc


def hit_radius(S):
    sc = SCALE_F * S / 100.0
    return max(HW_PX, HL_PX, TIP_PX * 0.55) * sc


def trace_shot(maze, x, y, ang, S, tanks, owner, max_ticks=60):
    """Virtual bullet along ang. Returns (hit_tick, hit_id, min_enemy_dist).
    hit_id == owner means the shot would bounce back and hit the shooter."""
    ux, uy = unit(ang)
    speed = BULLET_U * S / 50.0
    x, y = x + ux * MUZZLE * S, y + uy * MUZZLE * S
    vx, vy = ux * speed, uy * speed
    best_t, best_id, best_d = None, None, 1e9
    for t in range(1, max_ticks + 1):
        bounced = False
        for _ in range(7):
            x, y, vx, vy, h = bounce_step(maze, x, y, vx, vy)
            bounced = bounced or h
        for tk in tanks:
            if not tk.get("alive", True):
                continue
            tid = int(tk.get("id", -1))
            if tid == owner and t == 1 and not bounced:
                continue
            if in_tank(x, y, float(tk["x"]), float(tk["y"]), float(tk["angle"]), S):
                if best_t is None:
                    best_t, best_id = t, tid
        for tk in tanks:
            if not tk.get("alive", True) or int(tk.get("id", -1)) == owner:
                continue
            d = math.hypot(x - float(tk["x"]), y - float(tk["y"]))
            if d < best_d:
                best_d = d
        if best_t is not None:
            break
    return best_t, best_id, best_d


# ---------------------------------------------------------------------------
class Bot:
    def __init__(self):
        self.maze = None
        self.S = 128.0
        self._mkey = None
        self.prev_fire = False
        self.pending_fire = False
        self.prev_pos = {}
        self.vel = {}
        self.last_thought_t = -999
        self.last_say_t = -999
        self.thought = ""
        self.wander = 0.0
        self.last_xy = (0.0, 0.0)
        self.speed_hist = deque(maxlen=6)
        self.my_id = 0
        self.team = None
        self.crate_goal = None
        self.ticks = 0
        self.last_known_enemy = None  # (x, y, tick)

    def reply(self, obs, f=False, b=False, l=False, r=False, fire=False,
              thought=None, say=None):
        out = {"round": obs.get("round"), "tick": obs.get("tick"),
               "forward": bool(f), "backward": bool(b), "left": bool(l),
               "right": bool(r), "fire": bool(fire)}
        if thought is not None:
            out["thought"] = thought
        if say:
            out["say"] = say
        self.prev_fire = bool(fire)
        sys.stdout.write(json.dumps(out, ensure_ascii=False) + "\n")
        sys.stdout.flush()

    def think(self, obs, text):
        t = int(obs.get("tick") or 0)
        text = (text or "")[:8]
        if text != self.thought and t - self.last_thought_t >= THOUGHT_CD:
            self.thought = text
            self.last_thought_t = t
        return self.thought

    def say(self, obs, text):
        if not text:
            return None
        t = int(obs.get("tick") or 0)
        if t - self.last_say_t < SAY_CD:
            return None
        self.last_say_t = t
        return text[:64]

    # ---- main ----
    def on_tick(self, obs):
        t0 = time.perf_counter()
        deadline = t0 + 0.019

        me = obs.get("me") or {}
        self.my_id = int(obs.get("my_id", me.get("id", 0)))
        self.team = me.get("team")
        self.ticks += 1

        mz = obs.get("maze") or {}
        key = (mz.get("width"), mz.get("height"), mz.get("scale"),
               len(mz.get("walls") or []))
        if self._mkey != key:
            self.maze = Maze(mz)
            self._mkey = key
            self.S = self.maze.S
        S = self.S

        if not me.get("alive"):
            self.reply(obs, thought="")
            return

        mx, my = float(me["x"]), float(me["y"])
        mang = float(me.get("angle") or 0.0)
        weapon = me.get("weapon") or "bullet"
        equip = me.get("equipment")
        locked = bool(me.get("control_locked"))

        tanks, enemies = [], []
        for tk in (obs.get("tanks") or []):
            tanks.append(tk)
            if not tk.get("alive"):
                continue
            tid = int(tk.get("id", -1))
            if tid == self.my_id:
                continue
            if self.team is not None and tk.get("team") == self.team:
                continue
            enemies.append(tk)
            self.last_known_enemy = (float(tk["x"]), float(tk["y"]), self.ticks)

        for tk in tanks:
            tid = int(tk.get("id", -1))
            x, y = float(tk["x"]), float(tk["y"])
            if tid in self.prev_pos:
                px, py, pt = self.prev_pos[tid]
                dt = max(1, self.ticks - pt)
                self.vel[tid] = ((x - px) / dt, (y - py) / dt)
            self.prev_pos[tid] = (x, y, self.ticks)

        target = self.pick_target(mx, my, enemies, obs)

        # ---------- remote missile ----------
        rc = me.get("my_rc_missile")
        if rc is not None:
            l = r = False
            if target is not None:
                rvx, rvy = float(rc.get("vx") or 0), float(rc.get("vy") or 0)
                sp = math.hypot(rvx, rvy)
                cur = heading(rvx, rvy) if sp > 1e-6 else mang
                want = heading(float(target["x"]) - float(rc.get("x") or 0),
                               float(target["y"]) - float(rc.get("y") or 0))
                d = ang_diff(want, cur)
                l, r = d < -3, d > 3
            self.reply(obs, l=l, r=r, thought=self.think(obs, "遥控导弹"))
            return

        # ---------- death ray ----------
        if me.get("my_death_ray") is not None or (locked and weapon == "death_ray"):
            self.reply(obs, thought=self.think(obs, "死光"))
            return

        threats = self.assess_threats(obs, mx, my, deadline)

        # ---------- aim at target ----------
        aim = mang
        if target is not None:
            tvx, tvy = self.vel.get(int(target["id"]), (0.0, 0.0))
            aim = self.compute_aim(mx, my, float(target["x"]), float(target["y"]),
                                   tvx, tvy, weapon)

        # ---------- movement (first: fire spawns after driving) ----------
        turn_l = turn_r = fwd = back = False
        thought = ""

        if locked:
            self.reply(obs, thought=self.think(obs, "锁定"))
            return

        # 1) dodge: hard priority when a bullet is close
        if threats and threats[0]["sev"] < 9:
            bx, by, bvx, bvy = threats[0]["pv"]
            bl = math.hypot(bvx, bvy) or 1.0
            px, py = -bvy / bl, bvx / bl
            dx, dy = mx - bx, my - by
            if dx * px + dy * py < 0:
                px, py = -px, -py
            ed = ang_diff(heading(px, py), mang)
            turn_l, turn_r = ed < -8, ed > 8
            fwd = abs(ed) < 110
            back = abs(ed) > 150
            thought = self.think(obs, "闪避")
        else:
            # 2) face the enemy (or last known), keep mid range, always move
            face = aim if target is not None else None
            if face is None and self.last_known_enemy:
                lkx, lky, lkt = self.last_known_enemy
                if self.ticks - lkt < 80:
                    face = heading(lkx - mx, lky - my)
            if face is None:
                self.wander += 0.15
                face = mang + math.sin(self.wander) * 55
            fd = ang_diff(face, mang)
            turn_l, turn_r = fd < -5, fd > 5

            dist = 1e9
            if target is not None:
                dist = math.hypot(float(target["x"]) - mx, float(target["y"]) - my)
                los = not self.maze.seg_blocked(mx, my, float(target["x"]),
                                                float(target["y"]))
            else:
                los = False

            # crate pickup when it is roughly on the way / close
            self.crate_goal = None
            crates = obs.get("crates") or []
            if crates and not threats:
                best, best_d = None, 1e9
                for c in crates:
                    try:
                        cx, cy = float(c["x"]), float(c["y"])
                    except Exception:
                        continue
                    d = math.hypot(cx - mx, cy - my)
                    if d < best_d:
                        best, best_d = (cx, cy), d
                if best and best_d < 480 and (dist > 200 or best_d < 160):
                    self.crate_goal = best

            if self.crate_goal:
                gx, gy = self.crate_goal
                gd = ang_diff(heading(gx - mx, gy - my), mang)
                fwd = abs(gd) < 85 or abs(fd) < 40
                back = abs(gd) > 160
                thought = self.think(obs, "捡箱")
            elif target is not None and not los:
                # navigate through the maze toward the enemy
                sc, sr = self.maze.cell(mx, my)
                tc, tr = self.maze.cell(float(target["x"]), float(target["y"]))
                nxt = self.maze.step_cell(sc, sr, tc, tr)
                if nxt:
                    gd = ang_diff(heading(self.maze.center(*nxt)[0] - mx,
                                          self.maze.center(*nxt)[1] - my), mang)
                    fwd = abs(gd) < 95
                    back = abs(gd) > 160
                else:
                    fwd = abs(fd) < 80
                thought = self.think(obs, "绕路")
            else:
                # combat spacing
                if dist > 430:
                    fwd = abs(fd) < 85
                    back = False
                elif dist < 130:
                    back = abs(fd) < 70
                    fwd = False
                else:
                    fwd = abs(fd) < 55
                    back = abs(fd) > 160
                    if abs(fd) < 14:
                        if (self.ticks // 19) % 2 == 0:
                            turn_r = True
                        else:
                            turn_l = True
                thought = self.think(obs, "瞄准" if abs(fd) < 25 else "走位")

        # 3) anti-stuck: measure actual displacement while driving
        self.speed_hist.append(math.hypot(mx - self.last_xy[0], my - self.last_xy[1]))
        self.last_xy = (mx, my)
        if fwd and len(self.speed_hist) == 6 and max(self.speed_hist) < 0.45:
            fwd, back = False, True
            turn_l, turn_r = True, False
            thought = self.think(obs, "脱困")

        # ---------- fire (after driving: bullet spawns at post-move pose) ----------
        px, py, pa = self.predict_pose(mx, my, mang, fwd, back, turn_l, turn_r, S)
        aim2 = pa
        if target is not None:
            tvx, tvy = self.vel.get(int(target["id"]), (0.0, 0.0))
            aim2 = self.compute_aim(px, py, float(target["x"]), float(target["y"]),
                                    tvx, tvy, weapon)
        diff2 = ang_diff(aim2, pa)
        want = self.want_fire(obs, me, target, px, py, pa, diff2, weapon,
                              threats, tanks)
        fire = False
        if weapon == "gatling":
            fire = want
            self.pending_fire = False
        else:
            if want and not self.prev_fire:
                fire = True
                self.pending_fire = False
            elif want and self.prev_fire:
                fire = False
                self.pending_fire = True
            elif self.pending_fire:
                fire = True
                self.pending_fire = False

        say = None
        if self.team is not None:
            say = self.chat(obs, me, target, threats, enemies)

        self.reply(obs, f=fwd, b=back, l=turn_l, r=turn_r, fire=fire,
                   thought=thought or self.thought, say=say)

    def predict_pose(self, mx, my, mang, fwd, back, turn_l, turn_r, S):
        """Approximate tank pose after one tick of 5-substep driving (no walls)."""
        turn = (1 if turn_r else 0) - (1 if turn_l else 0)
        turn_deg = turn * 10.0
        speed_u = (4.0 if fwd else 0.0) - (2.5 if back else 0.0)
        step_u = speed_u / 5.0
        a = mang
        x, y = mx, my
        for _ in range(5):
            a += turn_deg / 5.0
            dx, dy = unit(a)
            x += dx * step_u * S / 50.0
            y += dy * step_u * S / 50.0
        return x, y, a % 360.0

    # ---- helpers ----
    def pick_target(self, mx, my, enemies, obs):
        if not enemies:
            return None
        focus = None
        for msg in (obs.get("team_msgs") or [])[-4:]:
            txt = str(msg.get("text") or "")
            if txt.startswith("集火"):
                digits = "".join(ch for ch in txt[2:] if ch.isdigit())
                if digits:
                    try:
                        focus = int(digits)
                    except Exception:
                        pass
        best, best_s = None, 1e18
        for e in enemies:
            ex, ey = float(e["x"]), float(e["y"])
            d = math.hypot(ex - mx, ey - my)
            s = d
            if focus is not None and int(e["id"]) == focus:
                s *= 0.25
            s *= 1.0 + 0.05 * float(e.get("score") or 0)
            if not self.maze.seg_blocked(mx, my, ex, ey):
                s *= 0.6
            if s < best_s:
                best_s, best = s, e
        return best

    def assess_threats(self, obs, mx, my, deadline):
        out = []
        rad = hit_radius(self.S) * 1.25
        for b in (obs.get("bullets") or []):
            if time.perf_counter() > deadline:
                break
            try:
                owner = int(b.get("owner", -1))
                bx, by = float(b["x"]), float(b["y"])
                bvx, bvy = float(b.get("vx") or 0), float(b.get("vy") or 0)
            except Exception:
                continue
            # own bullets only matter when they are coming back at us
            if owner == self.my_id and bvx * (mx - bx) + bvy * (my - by) <= 0:
                continue
            d0 = math.hypot(bx - mx, by - my)
            if d0 > 800:
                continue
            x, y, vx, vy = bx, by, bvx, bvy
            sev = None
            # near bullets need a longer look — they bounce and come back
            horizon = 40 if d0 < 350 else 18
            horizon = min(horizon, int(b.get("ticks_left") or 40))
            for t in range(1, horizon + 1):
                for _ in range(7):
                    x, y, vx, vy, _ = bounce_step(self.maze, x, y, vx, vy)
                d = math.hypot(x - mx, y - my)
                if d < rad * 3.2:
                    s = t * 0.8 + d * 0.01
                    if sev is None or s < sev:
                        sev = s
            if sev is not None:
                out.append({"pv": (bx, by, bvx, bvy), "sev": sev})
        out.sort(key=lambda d: d["sev"])
        return out

    def compute_aim(self, mx, my, tx, ty, tvx, tvy, weapon):
        speed = (LASER_U if weapon == "laser" else BULLET_U) * self.S / 50.0
        px, py = tx, ty
        for _ in range(3):
            d = math.hypot(px - mx, py - my) or 1.0
            tof = d / speed
            px = tx + tvx * tof
            py = ty + tvy * tof
        return heading(px - mx, py - my)

    def want_fire(self, obs, me, target, mx, my, mang, diff, weapon, threats, tanks):
        if target is None:
            return False
        tx, ty = float(target["x"]), float(target["y"])
        dist = math.hypot(tx - mx, ty - my)
        los = not self.maze.seg_blocked(mx, my, tx, ty)
        my_id = self.my_id

        if weapon == "bullet":
            if self.self_risk(obs, mx, my):
                return False
            dx, dy = unit(mang)
            mz = MUZZLE * self.S * 1.12
            if self.maze.solid(mx + dx * mz, my + dy * mz):
                return False
            tol = 10.0 + dist / 95.0
            if abs(diff) > tol:
                return False
            # pre-check: would this shot bounce back into me?
            hit_t, hit_id, min_d = trace_shot(
                self.maze, mx, my, mang, self.S, tanks, my_id, max_ticks=50)
            if hit_id == my_id:
                return False
            if hit_id == int(target["id"]):
                return True
            if los and min_d < hit_radius(self.S) * 2.0:
                return True
            # blind shots only if they really threaten the enemy
            if min_d < hit_radius(self.S) * 2.8 and dist < 380:
                return True
            return False

        if weapon == "laser":
            return abs(diff) <= 6.0 + dist / 180.0 and (los or abs(diff) < 8)

        if weapon == "frag":
            my_frag = me.get("my_frag")
            if my_frag:
                fx, fy = float(my_frag.get("x") or 0), float(my_frag.get("y") or 0)
                for e in tanks:
                    if not e.get("alive") or int(e.get("id", -1)) == my_id:
                        continue
                    if self.team is not None and e.get("team") == self.team:
                        continue
                    if math.hypot(fx - float(e["x"]), fy - float(e["y"])) < 170:
                        return True
                return False
            return abs(diff) < 16 and dist < 600

        if weapon == "homing":
            return abs(diff) < 22 and (los or dist > 160)

        if weapon == "mine":
            return (self.enemy_behind(mx, my, mang, tanks)
                    or (dist < 260 and abs(diff) > 80))

        if weapon == "death_ray":
            return abs(diff) < 10 and los and not threats

        if weapon == "remote":
            return abs(diff) < 12 and los

        if weapon == "gatling":
            return abs(diff) < 30 and (los or abs(diff) < 14)

        return False

    def enemy_behind(self, mx, my, mang, tanks):
        dx, dy = unit(mang)
        for e in tanks:
            if not e.get("alive") or int(e.get("id", -1)) == self.my_id:
                continue
            if self.team is not None and e.get("team") == self.team:
                continue
            ex, ey = float(e["x"]) - mx, float(e["y"]) - my
            if math.hypot(ex, ey) < 240 and (ex * dx + ey * dy) < 0:
                return True
        return False

    def self_risk(self, obs, mx, my):
        for b in (obs.get("bullets") or []):
            if int(b.get("owner", -1)) != self.my_id:
                continue
            try:
                bx, by = float(b["x"]), float(b["y"])
                bvx, bvy = float(b.get("vx") or 0), float(b.get("vy") or 0)
            except Exception:
                continue
            if math.hypot(mx - bx, my - by) > 350:
                continue
            x, y, vx, vy = bx, by, bvx, bvy
            for _t in range(12):
                for _s in range(7):
                    x, y, vx, vy, _ = bounce_step(self.maze, x, y, vx, vy)
                if math.hypot(x - mx, y - my) < hit_radius(self.S) * 1.6:
                    return True
        return False

    def chat(self, obs, me, target, threats, enemies):
        t = int(obs.get("tick") or 0)
        if target is not None and t % 28 == 1:
            return self.say(obs, f"集火{int(target['id'])}号")
        if threats and threats[0]["sev"] < 6 and t % 18 == 3:
            return self.say(obs, "躲子弹！")
        if t % 60 == 5:
            mx, my = float(me["x"]), float(me["y"])
            crates = obs.get("crates") or []
            if crates:
                cx = float(crates[0]["x"])
                return self.say(obs, ("左边有箱" if cx < mx else "右边有箱"))
            if enemies:
                return self.say(obs, "一起压上")
        return None


def main():
    bot = Bot()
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
        try:
            bot.on_tick(obs)
        except Exception:
            try:
                bot.reply(obs, thought="")
            except Exception:
                pass


if __name__ == "__main__":
    main()
