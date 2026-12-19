#!/usr/bin/env python3
"""Tank Trouble (Pure-4399 v4.0) Bot — HeliumTank v1.

Zero-dependency Python Bot powered by the official native simulator `tank_sim.dll`.
Core architecture:
  1. Per-round cached BFS maze graph + corner-safe waypoint following + anti-stuck.
  2. Exact survival screening via `sim.probe` (batches multiple 5-key maneuvers in native code)
     plus memory of settled/cloaked mines and enemy laser aimers / death rays.
  3. Weapon-aware aiming and firing using `sim.trace_bullet_hit` (bounce shots, shield piercing,
     frag manual detonate, laser extension past 200u, remote missile steering, gatling burst,
     death ray timing, mine placement, safe el_toro charge).
  4. Full friendly-fire avoidance, post-fire self-hit guard (normal bullet), aftermath survival.
  5. Meaningful `thought` (<= 8 chars) and team `say`/`team_msgs` coordination (<= 64 chars, >= 5 ticks).
"""
from __future__ import annotations

from collections import deque
import json
import math
import sys
import time
from pathlib import Path
from typing import Any

# Key bitmasks matching tank_sim.dll / rules.json
K_F = 1
K_B = 2
K_L = 4
K_R = 8
K_FIRE = 16

# Candidate dodge/drive maneuvers (mask, label)
MANEUVERS = [
    (0, "stop"),
    (K_F, "f"),
    (K_B, "b"),
    (K_L, "l"),
    (K_R, "r"),
    (K_F | K_L, "fl"),
    (K_F | K_R, "fr"),
    (K_B | K_L, "bl"),
    (K_B | K_R, "br"),
]

# Soft per-tick budget in seconds (standard hard limit is 25ms)
SOFT_BUDGET_S = 0.0155


def _load_sim_client():
    here = Path(__file__).resolve().parent
    for cand in (here, here.parent / "sdk"):
        if (cand / "sim_client.py").is_file():
            sys.path.insert(0, str(cand))
            from sim_client import SimClient  # type: ignore

            return SimClient
    raise RuntimeError("sim_client.py not found beside bot.py")


def norm_deg(a: float) -> float:
    return a % 360.0


def angle_diff(target: float, current: float) -> float:
    """Signed shortest angle delta in [-180, 180]. 0=North, 90=East clockwise."""
    return (target - current + 180.0) % 360.0 - 180.0


def dir_deg(dx: float, dy: float) -> float:
    """Pure-4399 angle: 0=Up(0,-1), 90=Right(+1,0), clockwise."""
    return math.degrees(math.atan2(dx, -dy)) % 360.0


def point_to_seg_dist(px: float, py: float, x1: float, y1: float, x2: float, y2: float) -> float:
    dx = x2 - x1
    dy = y2 - y1
    l2 = dx * dx + dy * dy
    if l2 <= 1e-9:
        return math.hypot(px - x1, py - y1)
    t = max(0.0, min(1.0, ((px - x1) * dx + (py - y1) * dy) / l2))
    return math.hypot(px - (x1 + t * dx), py - (y1 + t * dy))


class MazeGraph:
    """Grid BFS graph rebuilt once per round from `obs['maze']`."""

    def __init__(self, maze: dict[str, Any]) -> None:
        self.w = int(maze.get("width", 1))
        self.h = int(maze.get("height", 1))
        self.scale = float(maze.get("scale", 64.0))
        self.wall_t = float(maze.get("wall_thickness", 8.0))
        # blocked_r[y][x]: wall between (x,y) and (x+1,y)
        # blocked_d[y][x]: wall between (x,y) and (x,y+1)
        self.blocked_r = [[False] * self.w for _ in range(self.h)]
        self.blocked_d = [[False] * self.w for _ in range(self.h)]
        self.walls_raw: list[tuple[float, float, float, float]] = []

        s = self.scale if self.scale > 1e-6 else 1.0
        for seg in maze.get("walls") or []:
            if len(seg) != 4:
                continue
            x1, y1, x2, y2 = float(seg[0]), float(seg[1]), float(seg[2]), float(seg[3])
            self.walls_raw.append((x1, y1, x2, y2))
            if abs(x1 - x2) < abs(y1 - y2):
                # Vertical wall on grid line gx
                gx = int(round((x1 + x2) * 0.5 / s))
                ga = int(round(min(y1, y2) / s))
                gb = int(round(max(y1, y2) / s))
                if 0 < gx < self.w:
                    for gy in range(max(0, ga), min(self.h, gb)):
                        self.blocked_r[gy][gx - 1] = True
            else:
                # Horizontal wall on grid line gy
                gy = int(round((y1 + y2) * 0.5 / s))
                ga = int(round(min(x1, x2) / s))
                gb = int(round(max(x1, x2) / s))
                if 0 < gy < self.h:
                    for gx in range(max(0, ga), min(self.w, gb)):
                        self.blocked_d[gy - 1][gx] = True

        self._bfs_cache: dict[tuple[int, int], tuple[dict[tuple[int, int], int], dict[tuple[int, int], tuple[int, int]]]] = {}

    def cell_of(self, x: float, y: float) -> tuple[int, int]:
        s = self.scale
        cx = max(0, min(self.w - 1, int(x / s)))
        cy = max(0, min(self.h - 1, int(y / s)))
        return cx, cy

    def cell_center(self, cx: int, cy: int) -> tuple[float, float]:
        s = self.scale
        return (cx + 0.5) * s, (cy + 0.5) * s

    def neighbors(self, cx: int, cy: int):
        if cx > 0 and not self.blocked_r[cy][cx - 1]:
            yield (cx - 1, cy)
        if cx + 1 < self.w and not self.blocked_r[cy][cx]:
            yield (cx + 1, cy)
        if cy > 0 and not self.blocked_d[cy - 1][cx]:
            yield (cx, cy - 1)
        if cy + 1 < self.h and not self.blocked_d[cy][cx]:
            yield (cx, cy + 1)

    def bfs_from(self, src: tuple[int, int]):
        cached = self._bfs_cache.get(src)
        if cached is not None:
            return cached
        if len(self._bfs_cache) > 64:
            self._bfs_cache.clear()
        dist = {src: 0}
        prev: dict[tuple[int, int], tuple[int, int]] = {}
        q = deque([src])
        while q:
            u = q.popleft()
            d = dist[u]
            for v in self.neighbors(u[0], u[1]):
                if v not in dist:
                    dist[v] = d + 1
                    prev[v] = u
                    q.append(v)
        res = (dist, prev)
        self._bfs_cache[src] = res
        return res

    def distance(self, a: tuple[int, int], b: tuple[int, int]) -> int:
        if a == b:
            return 0
        dist, _ = self.bfs_from(a)
        return dist.get(b, 9999)

    def next_cell(self, src: tuple[int, int], dst: tuple[int, int]) -> tuple[int, int]:
        if src == dst:
            return dst
        # BFS from dst so we can read next step from src directly
        dist, prev = self.bfs_from(dst)
        if src not in dist:
            return dst
        return prev.get(src, dst)

    def has_los(self, x1: float, y1: float, x2: float, y2: float) -> bool:
        """Fast grid-segment check for straight line-of-sight between two points."""
        dx = x2 - x1
        dy = y2 - y1
        d = math.hypot(dx, dy)
        if d < 1e-6:
            return True
        steps = max(2, int(d / (self.scale * 0.2)))
        c0 = self.cell_of(x1, y1)
        for i in range(1, steps + 1):
            t = i / steps
            c1 = self.cell_of(x1 + dx * t, y1 + dy * t)
            if c1 != c0:
                if abs(c1[0] - c0[0]) + abs(c1[1] - c0[1]) != 1:
                    return False
                if c1[0] == c0[0] + 1 and self.blocked_r[c0[1]][c0[0]]:
                    return False
                if c1[0] == c0[0] - 1 and self.blocked_r[c1[1]][c1[0]]:
                    return False
                if c1[1] == c0[1] + 1 and self.blocked_d[c0[1]][c0[0]]:
                    return False
                if c1[1] == c0[1] - 1 and self.blocked_d[c1[1]][c1[0]]:
                    return False
                c0 = c1
        return True


class HeliumBot:
    def __init__(self) -> None:
        SimClient = _load_sim_client()
        self.sim = SimClient()
        self.sim.rules()
        self.round_no: int | None = None
        self.maze: MazeGraph | None = None
        self.warmed = False

        # Round-local state
        self.prev_fire = False
        self.last_normal_fire_tick = -999
        self.pos_hist: deque[tuple[float, float]] = deque(maxlen=16)
        self.stuck_timer = 0
        self.stuck_turn = K_R
        self.known_mines: list[tuple[int, float, float]] = []  # (owner, x, y)
        self.last_thought = ""
        self.last_thought_tick = -999
        self.last_say_tick = -999
        self.last_say_key = ""
        self.team_crate_claims: dict[int, tuple[int, int, int]] = {}  # from -> (gx, gy, tick)
        self.team_target_claims: dict[int, tuple[int, int]] = {}  # from -> (enemy_id, tick)
        self.announced_init = False
        self.announced_dead = False
        self.aim_scan_phase = 0

    def reset_round(self, obs: dict[str, Any]) -> None:
        self.round_no = obs.get("round")
        self.maze = MazeGraph(obs.get("maze") or {})
        self.prev_fire = False
        self.last_normal_fire_tick = -999
        self.pos_hist.clear()
        self.stuck_timer = 0
        self.stuck_turn = K_R if (int(obs.get("my_id", 0)) % 2 == 0) else K_L
        self.known_mines.clear()
        self.last_thought = ""
        self.last_thought_tick = -999
        self.last_say_tick = -999
        self.last_say_key = ""
        self.team_crate_claims.clear()
        self.team_target_claims.clear()
        self.announced_init = False
        self.announced_dead = False

    def _warmup(self, raw_line: str, obs: dict[str, Any], my_id: int) -> None:
        if self.warmed:
            return
        try:
            self.sim.load_obs(raw_line)
            tanks = obs.get("tanks") or []
            if len(tanks) >= 2:
                me = obs.get("me") or {}
                x = float(me.get("x", 100.0))
                y = float(me.get("y", 100.0))
                self.sim.trace_bullet_hit(x, y, 4.0, 0.0, owner=my_id, max_ticks=10, ticks_left=250)
                n = len(tanks)
                self.sim.probe([[[0] * n] * 2], watch=my_id)
        except Exception:
            pass
        self.warmed = True

    def _remember_mines(self, obs: dict[str, Any]) -> None:
        s = self.maze.scale if self.maze else 64.0
        dedup_r = 0.25 * s

        def add_mine(owner: int, x: float, y: float) -> None:
            for i, (mo, mx, my) in enumerate(self.known_mines):
                if math.hypot(mx - x, my - y) < dedup_r:
                    self.known_mines[i] = (owner, x, y)
                    return
            if len(self.known_mines) < 40:
                self.known_mines.append((owner, x, y))

        for m in obs.get("mines") or []:
            add_mine(int(m.get("owner", -1)), float(m["x"]), float(m["y"]))

        for ev in obs.get("events") or []:
            kind = ev.get("kind")
            if kind in ("mine_settled", "mine_armed"):
                add_mine(int(ev.get("owner", -1)), float(ev["x"]), float(ev["y"]))
            elif kind == "detonated" and ev.get("weapon") == "mine":
                ex, ey = float(ev["x"]), float(ev["y"])
                self.known_mines = [
                    (mo, mx, my) for (mo, mx, my) in self.known_mines if math.hypot(mx - ex, my - ey) > 0.35 * s
                ]

    def _parse_team_msgs(self, obs: dict[str, Any], tick: int) -> None:
        for msg in obs.get("team_msgs") or []:
            sender = int(msg.get("from", -1))
            text = str(msg.get("text", ""))
            # Expected lightweight structured tags inside human-readable say
            if "箱(" in text:
                try:
                    part = text.split("箱(", 1)[1].split(")", 1)[0]
                    gx, gy = part.split(",")
                    self.team_crate_claims[sender] = (int(gx), int(gy), tick)
                except Exception:
                    pass
            elif "锁S" in text:
                try:
                    part = text.split("锁S", 1)[1].split("(", 1)[0].split(" ", 1)[0]
                    self.team_target_claims[sender] = (int(part), tick)
                except Exception:
                    pass

        # Expire old claims
        self.team_crate_claims = {k: v for k, v in self.team_crate_claims.items() if tick - v[2] <= 75}
        self.team_target_claims = {k: v for k, v in self.team_target_claims.items() if tick - v[1] <= 50}

    def _emit_thought(self, out: dict[str, Any], tick: int, text: str) -> None:
        t = text[:8]
        if not t:
            return
        if t != self.last_thought and tick - self.last_thought_tick >= 5:
            out["thought"] = t
            self.last_thought = t
            self.last_thought_tick = tick
        elif tick - self.last_thought_tick >= 50:
            out["thought"] = t
            self.last_thought = t
            self.last_thought_tick = tick

    def _emit_say(self, out: dict[str, Any], my_team: Any, tick: int, key: str, text: str, force: bool = False) -> None:
        if my_team is None or not text:
            return
        if tick - self.last_say_tick < 5:
            return
        if not force and key == self.last_say_key and tick - self.last_say_tick < 60:
            return
        out["say"] = text[:64]
        self.last_say_tick = tick
        self.last_say_key = key

    def _predict_bullet_hit(
        self, x: float, y: float, angle_deg: float, owner: int, max_ticks: int, speed_scale: float = 0.09
    ) -> dict[str, Any]:
        s = self.maze.scale if self.maze else 64.0
        rad = math.radians(angle_deg)
        muzzle = 0.28125 * s
        spd = speed_scale * s
        return self.sim.trace_bullet_hit(
            x + math.sin(rad) * muzzle,
            y - math.cos(rad) * muzzle,
            math.sin(rad) * spd,
            -math.cos(rad) * spd,
            owner=owner,
            max_ticks=max_ticks,
            ticks_left=250,
        )

    def _aim_laser_check(
        self, me: dict[str, Any], my_id: int, enemy_ids: set[int], ally_ids: set[int]
    ) -> tuple[bool, bool]:
        """Returns (hits_enemy, hits_self_or_ally) using extended laser trace (560 units)."""
        # First check with trace_bullet_hit with long range approximation
        s = self.maze.scale if self.maze else 64.0
        angle = float(me["angle"])
        # Laser travels up to 560 units (11.2 * scale). At 0.09*scale per tick, ~125 ticks.
        tr = self._predict_bullet_hit(float(me["x"]), float(me["y"]), angle, owner=my_id, max_ticks=125)
        ht = tr.get("hit_tank")
        if ht is not None:
            ht_i = int(ht)
            if ht_i == my_id or ht_i in ally_ids:
                return False, True
            if ht_i in enemy_ids:
                return True, False
        # Also ignore shield since laser pierces shield; if hit_shield we still check me.my_aimer segments
        aimer = me.get("my_aimer") or []
        if len(aimer) >= 2:
            return False, False
        return False, False

    def _remote_steer(
        self, me: dict[str, Any], enemies: list[dict[str, Any]], allies: list[dict[str, Any]]
    ) -> int:
        rc = me.get("my_rc_missile")
        if not rc or not enemies or not self.maze:
            return 0
        rx, ry = float(rc["x"]), float(rc["y"])
        vx, vy = float(rc.get("vx", 0.0)), float(rc.get("vy", 0.0))
        cur_ang = dir_deg(vx, vy) if math.hypot(vx, vy) > 1e-4 else float(rc.get("angle", 0.0))
        rc_cell = self.maze.cell_of(rx, ry)

        target = min(enemies, key=lambda e: self.maze.distance(rc_cell, self.maze.cell_of(float(e["x"]), float(e["y"]))))
        tc = self.maze.cell_of(float(target["x"]), float(target["y"]))
        if self.maze.has_los(rx, ry, float(target["x"]), float(target["y"])):
            gx, gy = float(target["x"]), float(target["y"])
        else:
            nc = self.maze.next_cell(rc_cell, tc)
            gx, gy = self.maze.cell_center(nc[0], nc[1])

        goal_ang = dir_deg(gx - rx, gy - ry)
        diff = angle_diff(goal_ang, cur_ang)
        if diff < -5.0:
            return K_L
        if diff > 5.0:
            return K_R
        return 0

    def _hazard_penalty(
        self, x: float, y: float, obs: dict[str, Any], my_id: int, ally_ids: set[int]
    ) -> float:
        """Static geometric hazard penalty for tie-breaking among probe-safe maneuvers."""
        s = self.maze.scale if self.maze else 64.0
        pen = 0.0

        # Avoid known mines (visible + remembered cloaked mines)
        for _mo, mx, my in self.known_mines:
            d = math.hypot(x - mx, y - my)
            safe_r = 0.65 * s
            if d < safe_r:
                pen += (safe_r - d) / s * 18.0

        # Avoid enemy laser aimers
        for am in obs.get("aimers") or []:
            owner = int(am.get("owner", -1))
            if owner == my_id or owner in ally_ids:
                continue
            pts = am.get("points") or []
            for i in range(len(pts) - 1):
                d = point_to_seg_dist(x, y, float(pts[i][0]), float(pts[i][1]), float(pts[i + 1][0]), float(pts[i + 1][1]))
                if d < 0.42 * s:
                    pen += (0.42 * s - d) / s * 14.0

        # Avoid active/charging death rays (pierce inner walls!)
        for dr in obs.get("death_rays") or []:
            owner = int(dr.get("owner", -1))
            if owner == my_id:
                continue
            org = dr.get("origin") or [0.0, 0.0]
            end = dr.get("end") or org
            d = point_to_seg_dist(x, y, float(org[0]), float(org[1]), float(end[0]), float(end[1]))
            if d < 0.7 * s:
                pen += (0.7 * s - d) / s * 30.0

        # Soft repulsion from nearby enemy bullets (even if probe doesn't hit within horizon)
        for b in obs.get("bullets") or []:
            bx, by = float(b["x"]), float(b["y"])
            d = math.hypot(x - bx, y - by)
            if d < 1.0 * s:
                pen += (1.0 * s - d) / s * 3.0

        # Keep slight spacing from fragments
        for p in obs.get("projectiles") or []:
            px, py = float(p["x"]), float(p["y"])
            d = math.hypot(x - px, y - py)
            if d < 1.1 * s:
                pen += (1.1 * s - d) / s * 6.0

        return pen

    def _choose_move_goal(
        self,
        obs: dict[str, Any],
        me: dict[str, Any],
        enemies: list[dict[str, Any]],
        allies: list[dict[str, Any]],
        tick: int,
    ) -> tuple[float, float, str, dict[str, Any] | None]:
        """Returns (goal_x, goal_y, reason_tag, target_enemy)."""
        assert self.maze is not None
        mx, my = float(me["x"]), float(me["y"])
        my_cell = self.maze.cell_of(mx, my)
        s = self.maze.scale
        weapon = str(me.get("weapon", "bullet"))
        has_equip = me.get("equipment") is not None

        # 1. Crate pickup if we have plain bullet and aren't in immediate danger
        crates = obs.get("crates") or []
        if crates and (weapon == "bullet" or not has_equip):
            claimed = {(gx, gy) for (gx, gy, _t) in self.team_crate_claims.values()}
            best_c = None
            best_score = 999999.0
            for c in crates:
                if c.get("weapon") is not None and weapon != "bullet":
                    continue
                if c.get("equip") is not None and has_equip:
                    continue
                cx, cy = float(c["x"]), float(c["y"])
                cc = self.maze.cell_of(cx, cy)
                d = self.maze.distance(my_cell, cc)
                # Prefer unclaimed crates in team games
                if cc in claimed:
                    d += 6
                if d < best_score:
                    best_score = d
                    best_c = (cx, cy, cc)
            if best_c is not None and best_score <= 10:
                nearest_enemy_d = min(
                    (self.maze.distance(my_cell, self.maze.cell_of(float(e["x"]), float(e["y"]))) for e in enemies),
                    default=99,
                )
                if best_score < nearest_enemy_d + 2:
                    return best_c[0], best_c[1], "crate", None

        # 2. Target enemy by maze distance (spread targets across team)
        if not enemies:
            return mx, my, "idle", None

        claimed_targets = {eid for (eid, _t) in self.team_target_claims.values()}

        def enemy_score(e: dict[str, Any]) -> float:
            d = float(self.maze.distance(my_cell, self.maze.cell_of(float(e["x"]), float(e["y"]))))
            if int(e["id"]) in claimed_targets and len(enemies) > 1:
                d += 3.0
            return d

        target = min(enemies, key=enemy_score)
        tx, ty = float(target["x"]), float(target["y"])
        tc = self.maze.cell_of(tx, ty)

        # If carrying mine, move near enemy corridor then keep spacing
        if weapon == "mine":
            nc = self.maze.next_cell(my_cell, tc)
            gx, gy = self.maze.cell_center(nc[0], nc[1])
            return gx, gy, "mine", target

        # If very close and has line of sight, don't ram blindly
        dist_euclid = math.hypot(tx - mx, ty - my)
        if self.maze.has_los(mx, my, tx, ty):
            if dist_euclid > 1.35 * s or weapon == "el_toro":
                return tx, ty, "engage", target
            # Strafe/keep comfortable distance
            ang = dir_deg(mx - tx, my - ty)
            rad = math.radians(ang)
            return mx + math.sin(rad) * s * 0.8, my - math.cos(rad) * s * 0.8, "kite", target

        nc = self.maze.next_cell(my_cell, tc)
        gx, gy = self.maze.cell_center(nc[0], nc[1])
        return gx, gy, "chase", target

    def _find_bounce_aim_angle(
        self,
        me: dict[str, Any],
        my_id: int,
        enemy_ids: set[int],
        ally_ids: set[int],
        t_start: float,
    ) -> tuple[bool, float | None, bool]:
        """Returns (shoot_now, best_turn_angle, hit_shield_only)."""
        angle = float(me["angle"])
        mx, my = float(me["x"]), float(me["y"])
        weapon = str(me.get("weapon", "bullet"))
        pierces_shield = weapon != "bullet"

        # 1. Check current muzzle direction first
        tr0 = self._predict_bullet_hit(mx, my, angle, owner=my_id, max_ticks=95 if not pierces_shield else 120)
        ht0 = tr0.get("hit_tank")
        if ht0 is not None:
            ht0_i = int(ht0)
            if ht0_i in enemy_ids:
                return True, angle, False
            if ht0_i == my_id or ht0_i in ally_ids:
                # Current muzzle kills self or ally
                pass
        elif tr0.get("hit_shield") and pierces_shield:
            # Special weapon pierces shield; approximate ok if no self/ally hit
            return True, angle, False

        # 2. Fast angular sweep for bounce shot opportunities (respecting soft budget)
        best_ang: float | None = None
        best_ticks = 9999
        # Alternate offset pattern so over time we cover full 360° quickly
        offsets = (
            -12, 12, -24, 24, -36, 36, -50, 50, -65, 65, -80, 80,
            -100, 100, -120, 120, -145, 145, -170, 170,
        )
        # Rotate through subsets slightly if budget tight
        for off in offsets:
            if time.perf_counter() - t_start > SOFT_BUDGET_S * 0.65:
                break
            cand_ang = norm_deg(angle + off)
            tr = self._predict_bullet_hit(mx, my, cand_ang, owner=my_id, max_ticks=85)
            ht = tr.get("hit_tank")
            if ht is not None and int(ht) in enemy_ids:
                tk = int(tr.get("ticks", 99))
                if tk < best_ticks:
                    best_ticks = tk
                    best_ang = cand_ang
                    if tk <= 18:
                        break
        return False, best_ang, bool(tr0.get("hit_shield") and not pierces_shield)

    def _safe_move_with_probe(
        self,
        obs: dict[str, Any],
        me: dict[str, Any],
        my_id: int,
        my_idx: int,
        desired_mask: int,
        goal_x: float,
        goal_y: float,
        ally_ids: set[int],
        tick: int,
        t_start: float,
    ) -> tuple[int, bool]:
        """Returns (chosen_mask, dodging_active)."""
        tanks = obs.get("tanks") or []
        n = len(tanks)
        if n < 2 or my_idx < 0:
            return desired_mask, False

        bullets = obs.get("bullets") or []
        projs = obs.get("projectiles") or []
        lasers = obs.get("lasers") or []
        drays = obs.get("death_rays") or []
        mines = obs.get("mines") or []
        has_threats = bool(bullets or projs or lasers or drays or mines)

        # Post-fire self-hit guard for normal bullet (holding forward for 2 ticks after firing kills self!)
        just_fired_normal = (tick - self.last_normal_fire_tick) in (1, 2)

        mx, my = float(me["x"]), float(me["y"])
        ang = float(me["angle"])
        s = self.maze.scale if self.maze else 64.0
        spd_f = 0.08 * s
        spd_b = 0.05 * s

        def approx_pos(mask: int) -> tuple[float, float]:
            da = 0.0
            if mask & K_L:
                da -= 10.0
            if mask & K_R:
                da += 10.0
            na = math.radians(ang + da)
            dist = 0.0
            if mask & K_F:
                dist += spd_f
            if mask & K_B:
                dist -= spd_b
            return mx + math.sin(na) * dist, my - math.cos(na) * dist

        # If no active projectiles, still avoid mines / aimers / post-fire forward
        if not has_threats:
            if just_fired_normal and (desired_mask & K_F):
                desired_mask &= ~K_F
            return desired_mask, False

        # Build horizon plans for sim.probe
        horizon = 14 if len(bullets) + len(projs) <= 10 else 10
        if n >= 6:
            horizon = min(horizon, 9)

        # Avoid wasting budget in big games
        if time.perf_counter() - t_start > SOFT_BUDGET_S * 0.8:
            if just_fired_normal and (desired_mask & K_F):
                desired_mask &= ~K_F
            return desired_mask, False

        # Always include desired_mask first (minus fire bits for pure movement test)
        move_desired = desired_mask & (K_F | K_B | K_L | K_R)
        cand_masks: list[int] = [move_desired]
        for m, _lbl in MANEUVERS:
            if m != move_desired:
                cand_masks.append(m)

        # Also prevent holding forward right after firing normal bullet unless it's the only safe option
        plans = []
        for m in cand_masks:
            row = [0] * n
            row[my_idx] = m
            plans.append([row] * horizon)

        try:
            results = self.sim.probe(plans, watch=my_id)
        except Exception:
            if just_fired_normal and (desired_mask & K_F):
                desired_mask &= ~K_F
            return desired_mask, False

        best_mask = move_desired
        best_score = -1e18
        desired_safe = False

        goal_ang = dir_deg(goal_x - mx, goal_y - my) if math.hypot(goal_x - mx, goal_y - my) > 1e-3 else ang

        for idx, (m, res) in enumerate(zip(cand_masks, results)):
            ht = res.get("hit_tick")
            is_safe = ht is None
            if idx == 0 and is_safe:
                desired_safe = True

            px, py = approx_pos(m)
            # Base survival score
            if is_safe:
                sc = 1000.0
            else:
                sc = float(ht) * 40.0

            # Penalize self-hit post-fire forward
            if just_fired_normal and (m & K_F):
                sc -= 120.0

            # Geometric hazard tie-breaker (cloaked mines, aimers, death rays)
            sc -= self._hazard_penalty(px, py, obs, my_id, ally_ids)

            # Goal alignment preference
            if m == move_desired:
                sc += 12.0
            else:
                d_goal = math.hypot(goal_x - px, goal_y - py)
                d_now = math.hypot(goal_x - mx, goal_y - my)
                sc += (d_now - d_goal) / s * 8.0
                da = 0.0
                if m & K_L:
                    da -= 10.0
                if m & K_R:
                    da += 10.0
                sc -= abs(angle_diff(goal_ang, ang + da)) * 0.04

            if sc > best_score:
                best_score = sc
                best_mask = m

        return best_mask, (not desired_safe)

    def decide(self, raw_line: str, obs: dict[str, Any]) -> dict[str, Any]:
        t_start = time.perf_counter()
        if obs.get("round") != self.round_no or self.maze is None:
            self.reset_round(obs)

        round_no = obs.get("round")
        tick = int(obs.get("tick", 0))
        my_id = int(obs.get("my_id", 0))
        tanks = obs.get("tanks") or []
        my_idx = -1
        my_tank: dict[str, Any] | None = None
        for i, t in enumerate(tanks):
            if int(t.get("id", -1)) == my_id:
                my_idx = i
                my_tank = t
                break
        me = {**(my_tank or {}), **(obs.get("me") or {})} if (my_tank or obs.get("me")) else {}
        my_team = me.get("team")

        out: dict[str, Any] = {
            "round": round_no,
            "tick": tick,
            "forward": False,
            "backward": False,
            "left": False,
            "right": False,
            "fire": False,
        }

        if tick == 0:
            self._warmup(raw_line, obs, my_id)

        self._parse_team_msgs(obs, tick)
        self._remember_mines(obs)

        # If dead, stay silent after one optional death callout
        if not me.get("alive"):
            if my_team is not None and not self.announced_dead and self.maze:
                gx, gy = self.maze.cell_of(float(me.get("x", 0.0)), float(me.get("y", 0.0)))
                self._emit_say(out, my_team, tick, "dead", f"我阵亡({gx},{gy})，注意补位", force=True)
                self.announced_dead = True
            self.prev_fire = False
            return out

        # Load current observation into native simulator
        self.sim.load_obs(raw_line)

        if my_team is not None and not self.announced_init and tick <= 3:
            self._emit_say(out, my_team, tick, "init", "开工，分散推进避免误伤", force=True)
            self.announced_init = True

        enemies: list[dict[str, Any]] = []
        allies: list[dict[str, Any]] = []
        enemy_ids: set[int] = set()
        ally_ids: set[int] = set()
        for t in tanks:
            if not t.get("alive"):
                continue
            tid = int(t.get("id", -1))
            if tid == my_id:
                continue
            if my_team is not None and t.get("team") == my_team:
                allies.append(t)
                ally_ids.add(tid)
            else:
                enemies.append(t)
                enemy_ids.add(tid)

        mx, my = float(me["x"]), float(me["y"])
        ang = float(me["angle"])
        s = self.maze.scale
        weapon = str(me.get("weapon", "bullet"))
        equip = me.get("equipment")
        phase = str(obs.get("phase", "playing"))

        # Handle control locked (e.g. remote missile steering or death ray charging)
        if me.get("control_locked"):
            if weapon == "remote" and me.get("my_rc_missile"):
                mask = self._remote_steer(me, enemies, allies)
                out["left"] = bool(mask & K_L)
                out["right"] = bool(mask & K_R)
                self._emit_thought(out, tick, "导引遥控")
                self.prev_fire = False
                return out
            if me.get("my_death_ray"):
                self._emit_thought(out, tick, "死光蓄力")
                self.prev_fire = False
                return out
            self.prev_fire = False
            return out

        # Aftermath: no enemies left, just survive remaining bullets/fragments!
        if phase == "aftermath" or not enemies:
            move_mask, dodging = self._safe_move_with_probe(
                obs, me, my_id, my_idx, 0, mx, my, ally_ids, tick, t_start
            )
            out["forward"] = bool(move_mask & K_F)
            out["backward"] = bool(move_mask & K_B)
            out["left"] = bool(move_mask & K_L)
            out["right"] = bool(move_mask & K_R)
            out["fire"] = False
            self.prev_fire = False
            self._emit_thought(out, tick, "残局避险" if dodging else "静候结算")
            return out

        # Stuck detection
        self.pos_hist.append((mx, my))
        if len(self.pos_hist) >= 12:
            ox, oy = self.pos_hist[0]
            if math.hypot(mx - ox, my - oy) < 0.08 * s and self.stuck_timer <= 0:
                self.stuck_timer = 10
                self.stuck_turn = K_L if self.stuck_turn == K_R else K_R

        # Choose tactical movement goal
        goal_x, goal_y, reason, target = self._choose_move_goal(obs, me, enemies, allies, tick)

        if reason == "crate" and my_team is not None:
            cgx, cgy = self.maze.cell_of(goal_x, goal_y)
            self._emit_say(out, my_team, tick, f"crate:{cgx},{cgy}", f"我去箱({cgx},{cgy})")
        elif target is not None and my_team is not None and tick % 35 == 0:
            tgx, tgy = self.maze.cell_of(float(target["x"]), float(target["y"]))
            tid = int(target["id"])
            self._emit_say(out, my_team, tick, f"tgt:{tid}", f"锁S{tid}({tgx},{tgy})")

        # Aim & fire logic
        fire = False
        aim_angle: float | None = None
        thought = "寻路推进"
        if reason == "crate":
            thought = "抢占道具"
        elif reason == "kite":
            thought = "拉扯周旋"

        # 1. Frag manual detonation when close to enemy and far from self/allies
        my_frag = me.get("my_frag")
        if weapon == "frag" and my_frag:
            fx, fy = float(my_frag["x"]), float(my_frag["y"])
            can_det = bool(my_frag.get("can_detonate", True))
            if can_det:
                d_en = min(math.hypot(fx - float(e["x"]), fy - float(e["y"])) for e in enemies)
                d_self = math.hypot(fx - mx, fy - my)
                d_ally = min((math.hypot(fx - float(a["x"]), fy - float(a["y"])) for a in allies), default=9999.0)
                if d_en < 1.15 * s and d_self > 1.25 * s and d_ally > 1.25 * s:
                    fire = not self.prev_fire
                    thought = "引爆破片"
        # 2. Gatling burst management
        elif weapon == "gatling":
            gat = me.get("gatling") or {}
            shots_left = int(gat.get("shots_left", 0))
            active = bool(gat.get("active", False))
            spinning = bool(gat.get("spinning", False))
            if active and shots_left <= 0:
                fire = False
                thought = "松开换弹"
            elif active and shots_left > 0:
                fire = True
                thought = "预热连射"
            elif not spinning:
                shoot_now, best_ang, _ = self._find_bounce_aim_angle(me, my_id, enemy_ids, ally_ids, t_start)
                if shoot_now:
                    fire = True
                    thought = "加特林射"
                elif best_ang is not None:
                    aim_angle = best_ang
                    thought = "瞄准连射"
        # 3. Laser (pierces shield, 560 units!)
        elif weapon == "laser":
            hits_en, hits_bad = self._aim_laser_check(me, my_id, enemy_ids, ally_ids)
            if hits_en and not hits_bad:
                fire = not self.prev_fire
                thought = "激光发射"
            else:
                shoot_now, best_ang, _ = self._find_bounce_aim_angle(me, my_id, enemy_ids, ally_ids, t_start)
                if shoot_now:
                    fire = not self.prev_fire
                    thought = "激光发射"
                elif best_ang is not None:
                    aim_angle = best_ang
                    thought = "激光瞄准"
        # 4. Death ray (pierces inner walls & shield, locks movement 15+30 ticks)
        elif weapon == "death_ray":
            if target is not None:
                tx, ty = float(target["x"]), float(target["y"])
                direct_ang = dir_deg(tx - mx, ty - my)
                diff = abs(angle_diff(direct_ang, ang))
                # Ensure no ally close to ray line
                ally_in_line = any(
                    point_to_seg_dist(float(a["x"]), float(a["y"]), mx, my, tx, ty) < 0.6 * s for a in allies
                )
                if diff < 12.0 and not ally_in_line and len(obs.get("bullets") or []) <= 4:
                    fire = not self.prev_fire
                    thought = "死光发射"
                else:
                    aim_angle = direct_ang
                    thought = "死光对准"
        # 5. Mine placement
        elif weapon == "mine":
            mines_left = int(me.get("mines_left", 0))
            if mines_left > 0:
                nearest_en = min(math.hypot(mx - float(e["x"]), my - float(e["y"])) for e in enemies)
                near_existing = any(math.hypot(mx - x, my - y) < 0.9 * s for (_o, x, y) in self.known_mines)
                if nearest_en < 2.2 * s and not near_existing:
                    fire = not self.prev_fire
                    thought = "布设地雷"
        # 6. Homing / Remote / Normal bullet
        else:
            can_fire_weapon = True
            if weapon == "bullet":
                can_fire_weapon = int(me.get("live_bullets", 0)) < int(me.get("max_bullets", 5))
            # Careful with el_toro: firing triggers charge!
            has_toro = isinstance(equip, dict) and equip.get("kind") == "el_toro" and equip.get("phase") == "ready"
            if has_toro:
                can_fire_weapon = False
                if target is not None:
                    d_en = math.hypot(float(target["x"]) - mx, float(target["y"]) - my)
                    g_ang = dir_deg(float(target["x"]) - mx, float(target["y"]) - my)
                    if (
                        d_en < 1.55 * s
                        and abs(angle_diff(g_ang, ang)) < 18.0
                        and self.maze.has_los(mx, my, float(target["x"]), float(target["y"]))
                    ):
                        fire = not self.prev_fire
                        thought = "蛮牛冲锋"
            elif can_fire_weapon:
                shoot_now, best_ang, hit_shield_only = self._find_bounce_aim_angle(
                    me, my_id, enemy_ids, ally_ids, t_start
                )
                if shoot_now:
                    # Rising edge or refill
                    if weapon == "bullet":
                        fire = not self.prev_fire
                    else:
                        fire = not self.prev_fire
                    thought = "开火击敌"
                elif best_ang is not None:
                    aim_angle = best_ang
                    thought = "反弹瞄准"
                elif hit_shield_only:
                    thought = "敌盾受阻"

        # Build desired movement mask
        if self.stuck_timer > 0:
            self.stuck_timer -= 1
            desired_mask = K_B | self.stuck_turn
            thought = "脱困转向"
        else:
            move_ang = dir_deg(goal_x - mx, goal_y - my) if math.hypot(goal_x - mx, goal_y - my) > 1e-3 else ang
            # If we have a crisp bounce shot angle and aren't grabbing a crate, prioritize turning to aim
            steer_ang = aim_angle if (aim_angle is not None and reason != "crate") else move_ang
            diff = angle_diff(steer_ang, ang)
            desired_mask = 0
            if diff < -5.5:
                desired_mask |= K_L
            elif diff > 5.5:
                desired_mask |= K_R
            move_diff = abs(angle_diff(move_ang, ang))
            if aim_angle is not None and reason != "crate":
                # Keep maneuvering slightly only if close to goal direction
                if move_diff < 35.0 and math.hypot(goal_x - mx, goal_y - my) > 0.6 * s:
                    desired_mask |= K_F
            else:
                if move_diff < 52.0:
                    desired_mask |= K_F
                elif move_diff > 135.0 and math.hypot(goal_x - mx, goal_y - my) < 1.8 * s:
                    desired_mask |= K_B

        # Safety screen with sim.probe
        move_mask, dodging = self._safe_move_with_probe(
            obs, me, my_id, my_idx, desired_mask, goal_x, goal_y, ally_ids, tick, t_start
        )
        if dodging:
            thought = "躲避弹幕"

        # Record normal bullet fire tick for the 2-tick forward self-hit rule
        if fire and weapon == "bullet":
            self.last_normal_fire_tick = tick

        out["forward"] = bool(move_mask & K_F)
        out["backward"] = bool(move_mask & K_B)
        out["left"] = bool(move_mask & K_L)
        out["right"] = bool(move_mask & K_R)
        out["fire"] = bool(fire)
        self.prev_fire = bool(fire)
        self._emit_thought(out, tick, thought)
        return out


def main() -> None:
    bot = HeliumBot()
    for line in sys.stdin:
        if not line.strip():
            continue
        obs = json.loads(line)
        typ = obs.get("type")
        if typ == "end":
            break
        if typ != "tick":
            continue
        action = bot.decide(line, obs)
        sys.stdout.write(json.dumps(action, ensure_ascii=False) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
